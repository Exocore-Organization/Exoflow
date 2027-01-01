# Pair a native ExoFlow client

> Start the [local runtime](SPLIT_RUNTIME.md) to reach the app drawer. Remote devices is an optional client for the standalone HTTPS host. Keep the host on a different port from the local runtime.

The host owns the conversation, workspace and tool permissions. The native client can read recent messages and propose a prompt for the host owner to review. Remote access starts off. Only pair devices whose users may see this conversation, including any sensitive material you put in it.

## Prepare the host

1. Open the workspace and conversation you want to share. Keep the workspace and session active while connected.
2. Choose the exact host interface. The local runtime uses `127.0.0.1:3210`. For same-device testing choose `127.0.0.1:3211` for the HTTPS host. To connect over a trusted private network, choose the host's specific private IP. Restrict incoming traffic to the approved device. Avoid public port forwarding.
3. On a Linux host with Bash, Python 3 and OpenSSL, run `bash exoflow-tui/scripts/remote-identity.sh 127.0.0.1` from the checkout. For another interface, substitute the selected IP. This generates a one-year certificate for that IP, prints its SHA-256 fingerprint and leaves existing files untouched.
4. Keep `remote/host.key` in the host's private profile with mode `0600`. The default Linux profile is `~/exocore/exoflow`. Transfer only the public `remote/host.pem` certificate. Check its fingerprint against the host over an independent trusted channel using `openssl x509 -in host.pem -noout -fingerprint -sha256`. You may also provision a trusted TLS certificate chain and matching PEM private key at those locations.
5. In the standalone interactive TUI, run `/remote on IP:3211` with the selected address in place of IP. Run `/remote pair phone` and transfer the private token through a confidential authenticated channel. Clear both clipboards and any clipboard history afterward. Revoke a lost token and pair again.

## Connect from the native app

Open **Remote devices → Add a computer** from the drawer or use `/devices`. Enter a display name, the host HTTPS origin including port and the private 64-character token. For a certificate created with the script, open **Private CA certificate** and paste the entire verified public PEM block. Leave it blank for a certificate trusted by the built-in WebPKI roots. On Android, **Paste token** and **Paste certificate** read one plain text clipboard item when tapped. Select **Connect**. The current flow uses manual entry. There is no camera or QR pairing.

The app holds one connection in memory. The Remote devices page shows the remote conversation while the main chat stays local. Closing the page leaves the connected session available. Closing an unfinished form cancels the attempt.

**Send for review** submits a text proposal. The owner can use `/remote accept` when idle or `/remote deny`. Delivery confirms receipt only. An interrupted request may have reached the host. Check with the owner before resending. The client never retries a submission automatically and cannot approve tools, execute terminal commands or stop a host task.

**Disconnect** clears the remote session and drops its token. Reopening the app requires pairing credentials again. Use `/remote revoke phone` on the host to invalidate the token, or `/remote off` to stop the listener.

## Host commands in the TUI

| Command | Effect |
| --- | --- |
| `/remote` | Inspect host status, paired devices and their sessions |
| `/remote on` | Enable loopback hosting with the prepared identity |
| `/remote on IP:port` | Enable a specific interface matching the certificate |
| `/remote pair phone` | Pair a device named phone and copy its private token to the host clipboard |
| `/remote pending` | Inspect a proposal and its source |
| `/remote accept` | Submit the reviewed proposal in Plan mode when idle |
| `/remote deny` | Dismiss the proposal |
| `/remote revoke phone` | Revoke the named device |
| `/remote off` | Stop and disable hosting |

## Limits and troubleshooting

- Each device is tied to one session and workspace. Access denied can mean the host changed sessions, revoked the device or received an incorrect token. The server stores token hashes. It supports 16 named devices.
- A TLS error can mean the certificate has expired, the IP or host name does not match, the trust certificate is missing, or the host is unreachable. The client requires HTTPS, checks certificate identity, disables redirects and connects directly.
- `GET /v1/session` returns up to 12 recent user and assistant messages, up to 2,048 characters each, and up to 4,096 characters of in-progress text. The client polls about once a second during a turn and every six seconds while idle, with backoff after transport failures. A stale view is labeled. Responses are limited to 256 KiB.
- `POST /v1/prompts` accepts a version 1 JSON envelope up to 8 KiB including its random request ID. Leading `/` or `!` commands are rejected. The host remembers up to 256 recent IDs while listening. A pending request or duplicate ID can cause a conflict.
- The Linux integration test uses an isolated profile, a temporary certificate and an ephemeral loopback port. With the TUI built in the repository target directory, run `EXOFLOW_TEST_TUI="$PWD/target/release/exoflow-tui" cargo test --manifest-path exoflow-app/Cargo.toml --release pair_to_real_host -- --ignored` from the repository root. Python 3 and OpenSSL are required.
