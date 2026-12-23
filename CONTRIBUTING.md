# Contributing

Bug reports, tests on real devices and changes are welcome.

## The most useful help right now

Version 0.0.1 has not been tried on a real phone, or in a conversation with the real Gemini. A
[report](https://github.com/mhammedamazil-hub/Open-livevoice/issues/new) about either helps a lot. Please say which device and
system version you used, what you did and what happened. **Remove your API key** from screenshots and logs.

## Changes to the code

1. The application lives in `rust/`. [How it works](rust/docs/HOW-IT-WORKS.md) is a good start, and the
   [README](README.md#build-it-yourself) says how to build it.
2. Before you open a pull request, run this in `rust/`:

   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```

3. GitHub checks the same on Linux, Windows and macOS, and the code for the browser, Android and iOS. If a check fails,
   the errors are on the summary page of the run.
4. Keep a pull request to one subject, and add a line to [CHANGELOG.md](CHANGELOG.md) if users will notice it.
5. If something was not tested, say so. [TESTING.md](rust/docs/TESTING.md) keeps track of that.

There is no license text in the repository yet (see the [README](README.md#license)). Until there is, please open an issue
before you put much work into a change.

## Making a release

1. Set the version in `rust/Cargo.toml`, run `cargo check` so that `Cargo.lock` follows, and describe the version in
   `CHANGELOG.md`.
2. Merge that to `main`.
3. Tag it and push the tag:

   ```bash
   git tag -a v0.0.2 -m "v0.0.2"
   git push origin v0.0.2
   ```

The *Release* workflow builds all packages and publishes them. If one system fails, nothing is published. Started by hand
from the *Actions* page, it builds everything without publishing.

**Android signing.** Android installs an update only over an app with the same signature. To give every release the same one,
make a key, keep a copy of it in a safe place, and add two repository secrets:

```bash
keytool -genkeypair -keystore penlight.keystore -alias penlight -keyalg RSA -keysize 4096 -validity 10000
base64 -w0 penlight.keystore        # secret ANDROID_KEYSTORE_BASE64
                                    # secret ANDROID_KEYSTORE_PASSWORD: the password you chose
```
