# Shipped root certificates

`cacert.pem` is the Mozilla root CA set as curl extracts it from NSS's
`certdata.txt` with `mk-ca-bundle.pl`.

- Origin: https://curl.se/ca/cacert.pem (https://curl.se/docs/caextract.html)
- Taken: 2026-12-12; "Certificate data from Mozilla as of: Thu Dec  3 04:12:02 2026 GMT"
  (five roots fewer than the extract of 2026-10-20: Buypass Class 2 and Class 3,
  QuoVadis Root CA 1 G3 and 3 G3, Certigna Root CA)
- SHA-256 of the file: e356a5219f234da64b8589947e3a6f1ed9fc0906358c8d354d804bf3c0ff2f12 (as published
  in `cacert.pem.sha256`, of the file with LF line ends as git stores it)
- License: the bundle is distributed under the Mozilla Public License 2.0
  (MPL-2.0), as noted on the extract page; `deny.toml` allows MPL-2.0.

The file is data, embedded by `net/certs/src/roots.rs`; only the
`CERTIFICATE` blocks and the title line above each are read. The titles
become the labels of the trusted CA entries seeded into the `*SYSTEM`
store on its creation.

## Updating

1. Download the new `cacert.pem` and `cacert.pem.sha256` from curl.se and
   check the hash.
2. Replace this file and the three lines above.
3. `cargo test -p certs roots` (the bundle must still parse to more than
   100 self-signed CA roots with unique titles).
4. An installed system picks the new set up through `certs::roots::seed`
   on the next first-IPL seeding or when a PTF runs it; existing entries
   are kept (matched by SHA-256 fingerprint), new roots are added, and
   roots Mozilla dropped are not removed automatically (the administrator
   removes them, since a site may rely on one). How the bundle reaches an
   installed system is `docs/SECURITY.md` §12.6.
