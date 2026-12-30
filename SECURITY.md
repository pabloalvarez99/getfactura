# Security

## Reporting a vulnerability

Do not open a public issue. Use **Security → Report a vulnerability** on the GitHub repository to send a private report.

Include the affected commit or version, the operating system and the steps to reproduce it with invented data. Never attach real certificates, CAF files, databases, backups or passwords.

Fixes go to `main`. There are no maintained release branches.

## Scope

getfactura runs locally. It does not connect to the SII and does not accept real certificates or CAF files. Reports of particular interest:

- a web page or another machine reaching the local server;
- one company reading or changing another's data;
- passwords or keys showing up in logs, errors or files;
- a backup or database accepted while damaged;
- a folio used twice without the program noticing.

## Known limits

- The database and backups are not encrypted. They hold company, customer and draft data in clear text; passwords are stored as Argon2id hashes. Use disk encryption.
- In test mode (`--prueba`) on Linux, the key that protects the invented signing keys sits next to the database. Whoever copies the folder has both.
- There is no TLS. Do not expose the server to a network through a proxy or tunnel.
- The `rsa` crate has a timing side channel (RUSTSEC-2023-0071). Here it only signs test documents locally, with blinding.
