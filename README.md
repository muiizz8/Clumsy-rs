# Clumsy-rs

Cross-platform network impairment tool built with Rust and Tauri. One shared
core engine (`crates/core`) runs all eight impairment modules over a
platform-specific packet backend (`crates/backend`):

| Platform | Backend | Status |
| -------- | ------- | ------ |
| Windows  | WinDivert | Supported |
| Linux    | NFQUEUE (netfilter netlink) | Supported |
| macOS    | Network Extension / PF | Future milestone (not implemented) |

## Running on Windows

Requirements:

- Windows with Administrator privileges (WinDivert needs a kernel driver).
- [WinDivert 2.2.2](https://github.com/basil00/WinDivert/releases) `WinDivert.dll`
  and `WinDivert64.sys` (or `WinDivert32.sys` on 32-bit) next to the executable.

Build and run (development server):

```sh
cargo install tauri-cli --version "^2"   # once
cd crates/app/ui && npm install
cd ../../..                               # back to repo root
cargo tauri dev
```

`cargo tauri dev` starts Vite on `http://localhost:1420` (via `beforeDevCommand`)
and launches the Tauri window with hot reload. For dev builds, copy `WinDivert.dll`
and `WinDivert64.sys` next to `target/debug/clumsy-rs.exe`, and launch the terminal
as Administrator before clicking Start.

If you don't want the Tauri CLI,
run `npm run dev` in `crates/app/ui` and `cargo run -p clumsy-rs` from the repo
root in a second terminal.

The `windivert` dependency has the `vendored` feature enabled, so its DLL and
import library are compiled from source during the build. Alternatively, set
`WINDIVERT_PATH` to a directory containing the official `WinDivert.dll`,
`WinDivert.lib`, and `WinDivert*.sys` files; it takes priority over `vendored`.
The `.sys` driver file must still be placed next to the executable in either case.

The filter field takes a [WinDivert filter string](https://reqrypt.org/windivert-doc.html#filter_language),
e.g. `outbound and ip`.

## Running on Linux

Requirements:

- Root or `CAP_NET_ADMIN` to bind an NFQUEUE netlink socket.
- Kernel `nfnetlink_queue` module and `nftables` (or `iptables`).
- A Netfilter rule that sends the traffic you want to impair to a queue number.
  The backend does **not** modify firewall rules for you.

Example with `nftables` (queue `0`):

```sh
sudo nft add table inet clumsy
sudo nft add chain inet clumsy output '{ type filter hook output priority 0; }'
sudo nft add rule inet clumsy output queue num 0
```

Or with `iptables`:

```sh
sudo iptables -t mangle -A OUTPUT -j NFQUEUE --queue-num 0
```

Enter the same queue number in the filter field (`0`, `queue=0`, or `nfqueue=0`;
default: `0`) and click Start. Stopping the app sends an `NF_ACCEPT` verdict for
packets held by impairment modules and unbinds the queue. Remove the firewall
rule when done:

```sh
sudo nft delete table inet clumsy
# or: sudo iptables -t mangle -D OUTPUT -j NFQUEUE --queue-num 0
```

Build and run with `cargo tauri dev` or `cargo run -p clumsy-rs` (as root or with
`CAP_NET_ADMIN`). No native libnetfilter_queue development library is required:
the backend speaks the netfilter netlink protocol directly via `libc`.

### Linux limitations

- **Filtering is done by Netfilter rules**, not by the filter field; the field
  only selects the NFQUEUE number. WinDivert filter syntax is rejected with a
  hint.
- **Duplicate has no visible effect** on Linux: NFQUEUE allows one verdict per
  queued packet, so extra copies of the same packet ID are ignored by the kernel.
- **Hook-based direction**: `PREROUTING`/`INPUT` are treated as inbound;
  `OUTPUT`/`POST_ROUTING`/`FORWARD` as outbound. For precise inbound/outbound
  separation, attach rules to `input` and `output` hooks.
- **Packet modification** (Tamper, Reset) is sent back with `NFQA_PAYLOAD`. The
  kernel validates IP length and header structure and drops packets that fail;
  truncated packets (`NFQA_CAP_LEN`) and GSO frames above 65531 bytes are not
  specially handled.
- Leaving a Netfilter rule in place while the app is stopped can cause traffic
  loss (no userspace verdicts are issued).

### macOS

macOS is intentionally not implemented in this phase. Packet interception there
requires a Network Extension with entitlements, a system extension/signed
bundle, and distribution review. It remains a separate future milestone.

## Tests

```sh
cargo test --workspace
```

Core module and pipeline tests run without privileges. Backend tests cover
netlink message encoding/decoding and the shared engine-to-backend interface;
live packet capture and reinjection must be verified on a host with elevated
privileges.
