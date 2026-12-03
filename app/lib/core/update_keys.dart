// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
// Public keys that may sign PC app updates (update.json -> update.json.sig).
// Only the PUBLIC half lives here; the private key stays on Eric's computer
// (made with tools/pc-update-signing/1-키만들기.bat) and nobody else has it.
// Empty list = the app never updates itself (safe default until Eric's key
// is added). To change keys later, ship a build that has BOTH the old and the
// new key, sign with the new one from then on, then drop the old one.
const updatePublicKeys = <String>[
  // Eric's key, made 2026-12-03 on his PC (private half only in %USERPROFILE%\BurumyUpdateKey).
  'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIGQ5aZVi3vrW0OvyZz7Fawz1VUxNILgKsFTSM3ILP3Dh burumy-update',
];
