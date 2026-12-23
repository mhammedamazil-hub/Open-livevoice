# Security

## Reporting a problem

Please do not describe a security problem in a public issue. Use
[*Report a vulnerability*](https://github.com/mhammedamazil-hub/Open-livevoice/security/advisories/new) on the *Security* page of this
repository. If that is not available, open an issue that only asks for a private contact.

Only the latest release gets fixes.

## Your API key

- The key goes to Google, over an encrypted connection, and nowhere else. It is not written to logs or to the settings file.
- It is kept in the system's keychain on Windows, macOS, Linux and iOS. On Android it is in the app's private folder,
  encrypted with a key that stays in Android's keystore.
- In the browser it is forgotten when the tab closes. If you turn on *Remember key*, it is in the browser's local storage, where
  other scripts on the same site could read it. Do not use that on a site you do not trust.
- If a key has leaked, delete it at <https://aistudio.google.com/app/apikey> and make a new one.
- Never commit a key, and never build one into a copy for others.

## Camera and microphone

- Nothing is sent before you flip the switch. While a conversation is on, your voice and one picture a second go to Google.
- On Google's free tier, what you send may be used to improve its products.

## The packages

The packages are built by GitHub Actions from the tagged source, and `SHA256SUMS.txt` has their checksums. They are not signed by an
identified developer. If you want to be sure, build them yourself.
