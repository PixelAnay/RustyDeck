//! Rule model and event-driven evaluation (BLUEPRINT 17.3). Pure logic: the agent supplies [`Facts`] and runs the
//! [`Effect`]s the [`Engine`] returns.

mod engine;
mod eval;
mod model;

pub use engine::{Effect, Engine, RuleStatus, TestReport};
pub use eval::{eval, Facts};
pub use model::{
    parse_hhmm, parse_rules, valid_push_key, Action, Cond, Op, Rule, RuleError, RuleSet,
    MAX_ACTIONS, MAX_CONDITIONS, MAX_DEPTH, MAX_RULES,
};

#[cfg(test)]
mod model_tests;
