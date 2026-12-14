# Certificate rotation

BLUEPRINT M5.7. Code: `crates/rustydeck-agent/src/rotate.rs`, `UsbIdentity::save` in `usb/cert.rs`.

## What rotation does
The agent has one TLS leaf, shared by the USB listener and the Wi-Fi listener. Files: `usb-cert.pem` and
`usb-key.pem` in the config folder.

1. `rotate_files(dir)` generates a new ECDSA P-256 pair and writes the key, then the certificate. It returns the old
   and the new SHA-256 fingerprint.
2. `repin_online(adb, new_fingerprint)` writes the new pin to every phone adb reports as ready, using the same
   `content insert` call as normal linking (`push_pin`). One failing phone does not stop the others.
3. The listeners are restarted so they load the new pair.

Order matters: a phone that was re-pinned before the restart reconnects to the new certificate without a break in its
own pin store. A phone that was not plugged in during step 2 is re-pinned the next time the device loop links it,
because linking always pushes the current pin.

## Protocol impact
- **Wire protocol:** none. No message type, field or version changes. The `proto` number stays.
- **USB phones:** no user action. The pin changes through the provider (`content://com.projectfuel.rustydeck.key/pin`),
  which the app already supports. A live WebSocket drops when the listener restarts and the app reconnects with the
  new pin.
- **Wi-Fi phones and paired browsers:** they pinned the old fingerprint (the `pin` returned by `/pair/claim`) and
  fail the TLS check against the new certificate. Their device record on the PC stays valid (the token is unchanged),
  but the phone must pair again to learn the new pin. The editor must say this before it rotates. The phone app
  should show "The computer's certificate changed. Pair again." when a pinned connection fails the pin check, not a
  generic network error.
- **mDNS:** the `fp` field in the announcement changes with the certificate (first 16 hex characters). Phones that
  discover by `fp` match need the new value from a fresh pairing.
- **Check code** (first 8 hex characters of the fingerprint, shown on both screens while pairing) changes too.

## Not wired yet
- No editor button and no route. Adding `POST /api/cert/rotate` is a local-only route (local session or bearer, not
  on USB or Wi-Fi), so it needs a row in the SECURITY.md route table and in `tests/routes.rs` in the same change.
- The listeners load the identity once at start, so a live restart of the USB and Wi-Fi listeners with the new pair
  is still to be written. Until then, rotating means the agent has to restart.
- Tests cover file rotation and per-phone failure handling. Re-pinning real phones has not been run on hardware.
