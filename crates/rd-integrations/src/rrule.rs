//! RFC 5545 recurrence rules (`RRULE`) expanded in local wall-clock time.
//!
//! The expansion works on `NaiveDateTime` (the event's own wall clock). The caller converts each result
//! to UTC through the event's time zone, which keeps "every Monday at 09:00" at 09:00 across DST changes.
//!
//! Supported: `FREQ` (YEARLY, MONTHLY, WEEKLY, DAILY, HOURLY, MINUTELY), `INTERVAL`, `COUNT`, `UNTIL`,
//! `BYMONTH`, `BYMONTHDAY` (negative values too), `BYYEARDAY`, `BYDAY` (with ordinals such as `1FR`, `-1SU`),
//! `BYHOUR`, `BYMINUTE`, `BYSECOND`, `BYSETPOS`, `WKST`. Rules with `BYWEEKNO` or `SECONDLY` are rejected
//! with an error so the caller can skip the event instead of showing wrong times.
//! Like most calendar software, `DTSTART` is an occurrence only when it matches the rule.

use std::collections::BTreeSet;

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Weekday};

use crate::IntegrationError;

const MAX_PERIODS: u32 = 200_000;
const MAX_EMPTY_RUN: u32 = 5_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freq {
    Yearly,
    Monthly,
    Weekly,
    Daily,
    Hourly,
    Minutely,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByDay {
    /// 0 = every such weekday, `n` = the n-th, `-n` = the n-th from the end.
    pub ord: i32,
    pub weekday: Weekday,
}

/// `UNTIL` as written in the rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Until {
    pub at: NaiveDateTime,
    /// The value ended in `Z`. Otherwise it is in the event's own zone.
    pub utc: bool,
    /// The value was a date (inclusive of the whole day).
    pub date_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RRule {
    pub freq: Freq,
    pub interval: u32,
    pub count: Option<u32>,
    pub until: Option<Until>,
    pub by_second: Vec<u32>,
    pub by_minute: Vec<u32>,
    pub by_hour: Vec<u32>,
    pub by_day: Vec<ByDay>,
    pub by_month_day: Vec<i32>,
    pub by_year_day: Vec<i32>,
    pub by_month: Vec<u32>,
    pub by_set_pos: Vec<i32>,
    pub wkst: Weekday,
}

fn err(msg: impl Into<String>) -> IntegrationError {
    IntegrationError::Parse(format!("RRULE: {}", msg.into()))
}

fn parse_weekday(s: &str) -> Option<Weekday> {
    Some(match s {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return None,
    })
}

fn int_list<T: std::str::FromStr + PartialOrd + Copy>(
    v: &str,
    ok: impl Fn(T) -> bool,
    what: &str,
) -> Result<Vec<T>, IntegrationError> {
    v.split(',')
        .map(|p| {
            p.trim()
                .trim_start_matches('+')
                .parse::<T>()
                .ok()
                .filter(|n| ok(*n))
                .ok_or_else(|| err(format!("bad {what} value {p:?}")))
        })
        .collect()
}

/// Parse `20250131`, `20250131T093000` or `20250131T093000Z`.
pub fn parse_ics_datetime(s: &str) -> Option<(NaiveDateTime, bool, bool)> {
    let s = s.trim();
    if s.len() == 8 {
        let d = NaiveDate::parse_from_str(s, "%Y%m%d").ok()?;
        return Some((d.and_time(NaiveTime::MIN), false, true));
    }
    let (body, utc) = s.strip_suffix('Z').map_or((s, false), |b| (b, true));
    let dt = NaiveDateTime::parse_from_str(body, "%Y%m%dT%H%M%S").ok()?;
    Some((dt, utc, false))
}

impl RRule {
    /// Parse the value of an `RRULE` property (without the `RRULE:` prefix).
    pub fn parse(text: &str) -> Result<Self, IntegrationError> {
        let mut r = RRule {
            freq: Freq::Daily,
            interval: 1,
            count: None,
            until: None,
            by_second: vec![],
            by_minute: vec![],
            by_hour: vec![],
            by_day: vec![],
            by_month_day: vec![],
            by_year_day: vec![],
            by_month: vec![],
            by_set_pos: vec![],
            wkst: Weekday::Mon,
        };
        let mut have_freq = false;
        for part in text.split(';').filter(|p| !p.trim().is_empty()) {
            let (k, v) = part
                .split_once('=')
                .ok_or_else(|| err(format!("bad part {part:?}")))?;
            let v = v.trim();
            match k.trim().to_ascii_uppercase().as_str() {
                "FREQ" => {
                    r.freq = match v.to_ascii_uppercase().as_str() {
                        "YEARLY" => Freq::Yearly,
                        "MONTHLY" => Freq::Monthly,
                        "WEEKLY" => Freq::Weekly,
                        "DAILY" => Freq::Daily,
                        "HOURLY" => Freq::Hourly,
                        "MINUTELY" => Freq::Minutely,
                        other => return Err(err(format!("unsupported FREQ {other}"))),
                    };
                    have_freq = true;
                }
                "INTERVAL" => {
                    r.interval = v
                        .parse::<u32>()
                        .ok()
                        .filter(|n| (1..=10_000).contains(n))
                        .ok_or_else(|| err("bad INTERVAL"))?;
                }
                "COUNT" => {
                    r.count = Some(
                        v.parse::<u32>()
                            .ok()
                            .filter(|n| *n >= 1)
                            .ok_or_else(|| err("bad COUNT"))?,
                    )
                }
                "UNTIL" => {
                    let (at, utc, date_only) =
                        parse_ics_datetime(v).ok_or_else(|| err("bad UNTIL"))?;
                    r.until = Some(Until { at, utc, date_only });
                }
                "BYSECOND" => r.by_second = int_list(v, |n: u32| n <= 59, "BYSECOND")?,
                "BYMINUTE" => r.by_minute = int_list(v, |n: u32| n <= 59, "BYMINUTE")?,
                "BYHOUR" => r.by_hour = int_list(v, |n: u32| n <= 23, "BYHOUR")?,
                "BYMONTHDAY" => {
                    r.by_month_day =
                        int_list(v, |n: i32| (1..=31).contains(&n.abs()), "BYMONTHDAY")?
                }
                "BYYEARDAY" => {
                    r.by_year_day = int_list(v, |n: i32| (1..=366).contains(&n.abs()), "BYYEARDAY")?
                }
                "BYMONTH" => r.by_month = int_list(v, |n: u32| (1..=12).contains(&n), "BYMONTH")?,
                "BYSETPOS" => {
                    r.by_set_pos = int_list(v, |n: i32| n != 0 && n.abs() <= 366, "BYSETPOS")?
                }
                "BYDAY" => {
                    r.by_day = v
                        .split(',')
                        .map(|p| {
                            let p = p.trim().to_ascii_uppercase();
                            if p.len() < 2 {
                                return Err(err(format!("bad BYDAY {p:?}")));
                            }
                            let (num, wd) = p.split_at(p.len() - 2);
                            let weekday =
                                parse_weekday(wd).ok_or_else(|| err(format!("bad BYDAY {p:?}")))?;
                            let ord = if num.is_empty() {
                                0
                            } else {
                                num.trim_start_matches('+')
                                    .parse::<i32>()
                                    .ok()
                                    .filter(|n| *n != 0 && n.abs() <= 53)
                                    .ok_or_else(|| err(format!("bad BYDAY {p:?}")))?
                            };
                            Ok(ByDay { ord, weekday })
                        })
                        .collect::<Result<_, _>>()?;
                }
                "WKST" => {
                    r.wkst =
                        parse_weekday(&v.to_ascii_uppercase()).ok_or_else(|| err("bad WKST"))?
                }
                "BYWEEKNO" => return Err(err("BYWEEKNO is not supported")),
                other => return Err(err(format!("unknown part {other}"))),
            }
        }
        if !have_freq {
            return Err(err("FREQ is missing"));
        }
        if r.count.is_some() && r.until.is_some() {
            return Err(err("COUNT and UNTIL together"));
        }
        Ok(r)
    }

    /// Occurrences with `from <= start < to`, in wall-clock time, at most `limit`.
    ///
    /// `until` is the rule's UNTIL already converted into the event's wall clock (inclusive).
    #[must_use]
    pub fn occurrences(
        &self,
        dtstart: NaiveDateTime,
        from: NaiveDateTime,
        to: NaiveDateTime,
        until: Option<NaiveDateTime>,
        limit: usize,
    ) -> Vec<NaiveDateTime> {
        let mut out = Vec::new();
        let mut seen = 0u32;
        let mut empty_run = 0u32;
        for k in 0..MAX_PERIODS {
            let Some((pstart, pend)) = self.period_bounds(dtstart, k) else {
                break;
            };
            if pstart > to.date() || until.is_some_and(|u| pstart > u.date()) {
                break;
            }
            if self.count.is_none() && pend < from.date() {
                continue;
            }
            let cands = self.candidates(dtstart, k, pstart);
            if cands.is_empty() {
                empty_run += 1;
                if empty_run > MAX_EMPTY_RUN {
                    break;
                }
                continue;
            }
            empty_run = 0;
            for c in cands {
                if until.is_some_and(|u| c > u) {
                    return out;
                }
                seen += 1;
                if self.count.is_some_and(|n| seen > n) || c >= to {
                    return out;
                }
                if c >= from {
                    out.push(c);
                    if out.len() >= limit {
                        return out;
                    }
                }
            }
        }
        out
    }

    fn period_bounds(&self, dtstart: NaiveDateTime, k: u32) -> Option<(NaiveDate, NaiveDate)> {
        let step = i64::from(self.interval) * i64::from(k);
        let d0 = dtstart.date();
        match self.freq {
            Freq::Yearly => {
                let y = i32::try_from(i64::from(d0.year()) + step).ok()?;
                Some((
                    NaiveDate::from_ymd_opt(y, 1, 1)?,
                    NaiveDate::from_ymd_opt(y, 12, 31)?,
                ))
            }
            Freq::Monthly => {
                let idx = i64::from(d0.year()) * 12 + i64::from(d0.month0()) + step;
                let y = i32::try_from(idx.div_euclid(12)).ok()?;
                let m = u32::try_from(idx.rem_euclid(12)).ok()? + 1;
                Some((
                    NaiveDate::from_ymd_opt(y, m, 1)?,
                    NaiveDate::from_ymd_opt(y, m, days_in_month(y, m))?,
                ))
            }
            Freq::Weekly => {
                let back = (7 + d0.weekday().num_days_from_monday()
                    - self.wkst.num_days_from_monday())
                    % 7;
                let ws = d0.checked_sub_signed(Duration::days(i64::from(back)))?;
                let s = ws.checked_add_signed(Duration::days(step * 7))?;
                Some((s, s.checked_add_signed(Duration::days(6))?))
            }
            Freq::Daily => {
                let d = d0.checked_add_signed(Duration::days(step))?;
                Some((d, d))
            }
            Freq::Hourly => {
                let d = dtstart.checked_add_signed(Duration::hours(step))?.date();
                Some((d, d))
            }
            Freq::Minutely => {
                let d = dtstart.checked_add_signed(Duration::minutes(step))?.date();
                Some((d, d))
            }
        }
    }

    fn candidates(&self, dtstart: NaiveDateTime, k: u32, pstart: NaiveDate) -> Vec<NaiveDateTime> {
        let step = i64::from(self.interval) * i64::from(k);
        let mut out: Vec<NaiveDateTime> = match self.freq {
            Freq::Hourly | Freq::Minutely => {
                let unit = if self.freq == Freq::Hourly {
                    Duration::hours(step)
                } else {
                    Duration::minutes(step)
                };
                let Some(dt) = dtstart.checked_add_signed(unit) else {
                    return vec![];
                };
                let ok = self.month_ok(dt.date())
                    && self.month_day_ok(dt.date())
                    && self.weekday_ok(dt.date())
                    && (self.by_hour.is_empty() || self.by_hour.contains(&dt.hour()))
                    && (self.by_minute.is_empty() || self.by_minute.contains(&dt.minute()));
                if ok {
                    vec![dt]
                } else {
                    vec![]
                }
            }
            _ => {
                let dates = self.dates(dtstart.date(), pstart);
                let times = self.times(dtstart.time());
                dates
                    .into_iter()
                    .flat_map(|d| times.iter().map(move |t| d.and_time(*t)))
                    .collect()
            }
        };
        out.sort();
        out.dedup();
        if !self.by_set_pos.is_empty() {
            let n = i64::try_from(out.len()).unwrap_or(0);
            let picked: BTreeSet<usize> = self
                .by_set_pos
                .iter()
                .filter_map(|p| {
                    let i = if *p > 0 {
                        i64::from(*p) - 1
                    } else {
                        n + i64::from(*p)
                    };
                    usize::try_from(i).ok().filter(|_| (0..n).contains(&i))
                })
                .collect();
            out = out
                .into_iter()
                .enumerate()
                .filter_map(|(i, d)| picked.contains(&i).then_some(d))
                .collect();
        }
        out.retain(|c| *c >= dtstart);
        out
    }

    fn times(&self, base: NaiveTime) -> Vec<NaiveTime> {
        let hours = if self.by_hour.is_empty() {
            vec![base.hour()]
        } else {
            self.by_hour.clone()
        };
        let mins = if self.by_minute.is_empty() {
            vec![base.minute()]
        } else {
            self.by_minute.clone()
        };
        let secs = if self.by_second.is_empty() {
            vec![base.second()]
        } else {
            self.by_second.clone()
        };
        let mut v = Vec::new();
        for h in &hours {
            for m in &mins {
                for s in &secs {
                    if let Some(t) = NaiveTime::from_hms_opt(*h, *m, *s) {
                        v.push(t);
                    }
                }
            }
        }
        v.sort();
        v.dedup();
        v
    }

    fn month_ok(&self, d: NaiveDate) -> bool {
        self.by_month.is_empty() || self.by_month.contains(&d.month())
    }

    fn month_day_ok(&self, d: NaiveDate) -> bool {
        if self.by_month_day.is_empty() {
            return true;
        }
        let n = i32::try_from(days_in_month(d.year(), d.month())).unwrap_or(31);
        let day = i32::try_from(d.day()).unwrap_or(0);
        self.by_month_day
            .iter()
            .any(|b| if *b > 0 { *b == day } else { n + 1 + *b == day })
    }

    /// Weekday limit that ignores ordinals (used by DAILY, WEEKLY, HOURLY).
    fn weekday_ok(&self, d: NaiveDate) -> bool {
        self.by_day.is_empty() || self.by_day.iter().any(|b| b.weekday == d.weekday())
    }

    fn dates(&self, start: NaiveDate, pstart: NaiveDate) -> Vec<NaiveDate> {
        match self.freq {
            Freq::Daily => {
                if self.month_ok(pstart) && self.month_day_ok(pstart) && self.weekday_ok(pstart) {
                    vec![pstart]
                } else {
                    vec![]
                }
            }
            Freq::Weekly => (0..7)
                .filter_map(|i| pstart.checked_add_signed(Duration::days(i)))
                .filter(|d| {
                    let wd_ok = if self.by_day.is_empty() {
                        d.weekday() == start.weekday()
                    } else {
                        self.weekday_ok(*d)
                    };
                    wd_ok && self.month_ok(*d) && self.month_day_ok(*d)
                })
                .collect(),
            Freq::Monthly => {
                if !self.by_month.is_empty() && !self.by_month.contains(&pstart.month()) {
                    return vec![];
                }
                self.month_dates(pstart.year(), pstart.month(), start.day())
            }
            Freq::Yearly => self.year_dates(pstart.year(), start),
            Freq::Hourly | Freq::Minutely => vec![],
        }
    }

    /// Dates inside one month for MONTHLY and YEARLY rules.
    fn month_dates(&self, y: i32, m: u32, start_day: u32) -> Vec<NaiveDate> {
        let n = days_in_month(y, m);
        let (first, last) = (
            NaiveDate::from_ymd_opt(y, m, 1),
            NaiveDate::from_ymd_opt(y, m, n),
        );
        let (Some(first), Some(last)) = (first, last) else {
            return vec![];
        };
        let mut set: BTreeSet<NaiveDate> = BTreeSet::new();
        if !self.by_month_day.is_empty() {
            let ni = i32::try_from(n).unwrap_or(31);
            for b in &self.by_month_day {
                let day = if *b > 0 { *b } else { ni + 1 + *b };
                if let Some(d) = u32::try_from(day)
                    .ok()
                    .and_then(|d| NaiveDate::from_ymd_opt(y, m, d))
                {
                    set.insert(d);
                }
            }
            if !self.by_day.is_empty() {
                let allowed = self.by_day_in(first, last);
                set.retain(|d| allowed.contains(d));
            }
        } else if !self.by_day.is_empty() {
            set = self.by_day_in(first, last);
        } else if let Some(d) = NaiveDate::from_ymd_opt(y, m, start_day) {
            set.insert(d);
        }
        set.into_iter().collect()
    }

    fn year_dates(&self, y: i32, start: NaiveDate) -> Vec<NaiveDate> {
        let (Some(jan1), Some(dec31)) = (
            NaiveDate::from_ymd_opt(y, 1, 1),
            NaiveDate::from_ymd_opt(y, 12, 31),
        ) else {
            return vec![];
        };
        if !self.by_year_day.is_empty() {
            let total = i32::try_from(dec31.ordinal()).unwrap_or(365);
            let mut set: BTreeSet<NaiveDate> = BTreeSet::new();
            for b in &self.by_year_day {
                let n = if *b > 0 { *b } else { total + 1 + *b };
                if let Some(d) = u32::try_from(n)
                    .ok()
                    .and_then(|n| NaiveDate::from_yo_opt(y, n))
                {
                    set.insert(d);
                }
            }
            set.retain(|d| self.month_ok(*d) && self.month_day_ok(*d) && self.weekday_ok(*d));
            return set.into_iter().collect();
        }
        if self.by_month.is_empty() && self.by_month_day.is_empty() && !self.by_day.is_empty() {
            return self.by_day_in(jan1, dec31).into_iter().collect();
        }
        let months: Vec<u32> = if !self.by_month.is_empty() {
            self.by_month.clone()
        } else if !self.by_month_day.is_empty() {
            (1..=12).collect()
        } else {
            vec![start.month()]
        };
        let mut v: Vec<NaiveDate> = months
            .iter()
            .flat_map(|m| self.month_dates(y, *m, start.day()))
            .collect();
        v.sort();
        v.dedup();
        v
    }

    /// Dates in `first..=last` selected by `by_day`, honoring ordinals relative to that range.
    fn by_day_in(&self, first: NaiveDate, last: NaiveDate) -> BTreeSet<NaiveDate> {
        let mut out = BTreeSet::new();
        for bd in &self.by_day {
            let all: Vec<NaiveDate> = first
                .iter_days()
                .take_while(|d| *d <= last)
                .filter(|d| d.weekday() == bd.weekday)
                .collect();
            if bd.ord == 0 {
                out.extend(all);
            } else {
                let n = i32::try_from(all.len()).unwrap_or(0);
                let idx = if bd.ord > 0 { bd.ord - 1 } else { n + bd.ord };
                if let Some(d) = usize::try_from(idx).ok().and_then(|i| all.get(i)) {
                    out.insert(*d);
                }
            }
        }
        out
    }
}

#[must_use]
pub fn days_in_month(y: i32, m: u32) -> u32 {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    NaiveDate::from_ymd_opt(ny, nm, 1)
        .and_then(|d| d.pred_opt())
        .map_or(28, |d| d.day())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dt(y: i32, m: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, mi, 0)
            .unwrap()
    }

    fn all(rule: &str, start: NaiveDateTime) -> Vec<NaiveDateTime> {
        let r = RRule::parse(rule).unwrap();
        r.occurrences(
            start,
            start,
            dt(2100, 1, 1, 0, 0),
            r.until.map(|u| u.at),
            1000,
        )
    }

    fn days(v: &[NaiveDateTime]) -> Vec<(i32, u32, u32)> {
        v.iter().map(|d| (d.year(), d.month(), d.day())).collect()
    }

    #[test]
    fn daily_count_and_interval() {
        let s = dt(1997, 9, 2, 9, 0);
        let v = all("FREQ=DAILY;COUNT=10", s);
        assert_eq!(v.len(), 10);
        assert_eq!(v[9], dt(1997, 9, 11, 9, 0));
        let v = all("FREQ=DAILY;INTERVAL=10;COUNT=5", s);
        assert_eq!(
            days(&v),
            [
                (1997, 9, 2),
                (1997, 9, 12),
                (1997, 9, 22),
                (1997, 10, 2),
                (1997, 10, 12)
            ]
        );
    }

    #[test]
    fn weekly_interval_byday_wkst() {
        // RFC 5545 section 3.8.5.3
        let v = all(
            "FREQ=WEEKLY;INTERVAL=2;COUNT=8;WKST=SU;BYDAY=TU,TH",
            dt(1997, 9, 2, 9, 0),
        );
        assert_eq!(
            days(&v),
            [
                (1997, 9, 2),
                (1997, 9, 4),
                (1997, 9, 16),
                (1997, 9, 18),
                (1997, 9, 30),
                (1997, 10, 2),
                (1997, 10, 14),
                (1997, 10, 16)
            ]
        );
    }

    #[test]
    fn weekly_defaults_to_the_start_weekday() {
        let v = all("FREQ=WEEKLY;COUNT=3", dt(2025, 1, 6, 8, 30));
        assert_eq!(days(&v), [(2025, 1, 6), (2025, 1, 13), (2025, 1, 20)]);
    }

    #[test]
    fn monthly_first_friday() {
        let v = all("FREQ=MONTHLY;COUNT=10;BYDAY=1FR", dt(1997, 9, 5, 9, 0));
        assert_eq!(
            days(&v),
            [
                (1997, 9, 5),
                (1997, 10, 3),
                (1997, 11, 7),
                (1997, 12, 5),
                (1998, 1, 2),
                (1998, 2, 6),
                (1998, 3, 6),
                (1998, 4, 3),
                (1998, 5, 1),
                (1998, 6, 5)
            ]
        );
    }

    #[test]
    fn monthly_negative_month_day() {
        let v = all("FREQ=MONTHLY;BYMONTHDAY=-3;COUNT=6", dt(1997, 9, 2, 9, 0));
        assert_eq!(
            days(&v),
            [
                (1997, 9, 28),
                (1997, 10, 29),
                (1997, 11, 28),
                (1997, 12, 29),
                (1998, 1, 29),
                (1998, 2, 26)
            ]
        );
    }

    #[test]
    fn monthly_last_workday_with_setpos() {
        let v = all(
            "FREQ=MONTHLY;COUNT=3;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1",
            dt(1997, 9, 29, 9, 0),
        );
        assert_eq!(days(&v), [(1997, 9, 30), (1997, 10, 31), (1997, 11, 28)]);
    }

    #[test]
    fn monthly_day_31_skips_short_months() {
        let v = all("FREQ=MONTHLY;COUNT=4", dt(2025, 1, 31, 12, 0));
        assert_eq!(
            days(&v),
            [(2025, 1, 31), (2025, 3, 31), (2025, 5, 31), (2025, 7, 31)]
        );
    }

    #[test]
    fn yearly_leap_day_and_months() {
        let v = all("FREQ=YEARLY;COUNT=3", dt(2024, 2, 29, 12, 0));
        assert_eq!(days(&v), [(2024, 2, 29), (2028, 2, 29), (2032, 2, 29)]);
        let v = all("FREQ=YEARLY;BYMONTH=6,7;COUNT=4", dt(1997, 6, 10, 9, 0));
        assert_eq!(
            days(&v),
            [(1997, 6, 10), (1997, 7, 10), (1998, 6, 10), (1998, 7, 10)]
        );
    }

    #[test]
    fn yearly_ordinal_weekday_of_the_year() {
        let v = all("FREQ=YEARLY;BYDAY=20MO;COUNT=3", dt(1997, 5, 19, 9, 0));
        assert_eq!(days(&v), [(1997, 5, 19), (1998, 5, 18), (1999, 5, 17)]);
    }

    #[test]
    fn yearly_us_election_day() {
        // Tuesday after the first Monday of November: BYMONTHDAY=2..8 limited by BYDAY=TU.
        let v = all(
            "FREQ=YEARLY;INTERVAL=4;BYMONTH=11;BYDAY=TU;BYMONTHDAY=2,3,4,5,6,7,8;COUNT=3",
            dt(1996, 11, 5, 9, 0),
        );
        assert_eq!(days(&v), [(1996, 11, 5), (2000, 11, 7), (2004, 11, 2)]);
    }

    #[test]
    fn yearly_by_year_day() {
        let v = all(
            "FREQ=YEARLY;INTERVAL=3;COUNT=4;BYYEARDAY=1,100,200",
            dt(1997, 1, 1, 9, 0),
        );
        assert_eq!(
            days(&v),
            [(1997, 1, 1), (1997, 4, 10), (1997, 7, 19), (2000, 1, 1)]
        );
    }

    #[test]
    fn until_is_inclusive_and_stops() {
        let s = dt(2025, 1, 1, 9, 0);
        let r = RRule::parse("FREQ=DAILY;UNTIL=20250103T090000Z").unwrap();
        assert!(r.until.unwrap().utc);
        let v = r.occurrences(s, s, dt(2030, 1, 1, 0, 0), Some(r.until.unwrap().at), 100);
        assert_eq!(v.len(), 3);
    }

    #[test]
    fn multiple_times_per_day() {
        let v = all("FREQ=DAILY;COUNT=4;BYHOUR=9,17", dt(2025, 3, 3, 9, 0));
        assert_eq!(
            v,
            [
                dt(2025, 3, 3, 9, 0),
                dt(2025, 3, 3, 17, 0),
                dt(2025, 3, 4, 9, 0),
                dt(2025, 3, 4, 17, 0)
            ]
        );
    }

    #[test]
    fn hourly_with_limits() {
        let v = all("FREQ=HOURLY;INTERVAL=6;COUNT=5", dt(2025, 3, 3, 0, 0));
        assert_eq!(v[4], dt(2025, 3, 4, 0, 0));
        let v = all("FREQ=HOURLY;BYHOUR=9,10;COUNT=3", dt(2025, 3, 3, 8, 0));
        assert_eq!(
            v,
            [
                dt(2025, 3, 3, 9, 0),
                dt(2025, 3, 3, 10, 0),
                dt(2025, 3, 4, 9, 0)
            ]
        );
    }

    #[test]
    fn window_skips_ahead_without_count() {
        let r = RRule::parse("FREQ=WEEKLY;BYDAY=MO").unwrap();
        let s = dt(2020, 1, 6, 9, 0);
        let v = r.occurrences(s, dt(2025, 6, 1, 0, 0), dt(2025, 6, 15, 0, 0), None, 100);
        assert_eq!(days(&v), [(2025, 6, 2), (2025, 6, 9)]);
    }

    #[test]
    fn count_is_honored_before_the_window() {
        let r = RRule::parse("FREQ=DAILY;COUNT=10").unwrap();
        let s = dt(2025, 1, 1, 9, 0);
        let v = r.occurrences(s, dt(2025, 1, 9, 0, 0), dt(2025, 2, 1, 0, 0), None, 100);
        assert_eq!(days(&v), [(2025, 1, 9), (2025, 1, 10)]);
    }

    #[test]
    fn impossible_rule_terminates() {
        let v = all("FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30", dt(2025, 2, 1, 9, 0));
        assert_eq!(v, Vec::<NaiveDateTime>::new());
    }

    #[test]
    fn limit_caps_results() {
        let r = RRule::parse("FREQ=DAILY").unwrap();
        let s = dt(2025, 1, 1, 9, 0);
        assert_eq!(r.occurrences(s, s, dt(2090, 1, 1, 0, 0), None, 7).len(), 7);
    }

    #[test]
    fn parse_errors() {
        for bad in [
            "",
            "INTERVAL=2",
            "FREQ=SECONDLY",
            "FREQ=DAILY;INTERVAL=0",
            "FREQ=DAILY;COUNT=0",
            "FREQ=DAILY;COUNT=2;UNTIL=20250101",
            "FREQ=YEARLY;BYWEEKNO=20",
            "FREQ=WEEKLY;BYDAY=XX",
            "FREQ=WEEKLY;BYDAY=0MO",
            "FREQ=MONTHLY;BYMONTHDAY=32",
            "FREQ=MONTHLY;BYSETPOS=0",
            "FREQ=DAILY;FOO=1",
            "garbage",
        ] {
            assert!(RRule::parse(bad).is_err(), "{bad:?} must fail");
        }
        assert!(RRule::parse("freq=weekly;byday=-1su,+2tu").is_ok());
    }

    #[test]
    fn days_in_month_handles_leap_years() {
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2100, 2), 28);
        assert_eq!(days_in_month(2025, 12), 31);
    }
}
