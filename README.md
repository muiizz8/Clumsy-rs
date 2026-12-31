# clumsy-rs

**clumsy-rs** is a cross-platform network impairment desktop application for testing how applications behave under unreliable network conditions. It combines a shared Rust packet-processing engine with a Tauri desktop interface and platform-specific capture backends.

## Features

- Eight configurable impairment modules
- Independent inbound and outbound controls
- Live engine statistics
- Save, load, and delete named presets
- Command-line startup options for filters, presets, modules, and timeouts
- A shared core engine that is independent of the desktop and platform backends

## Impairment Modules

| Module | Description | Key settings |
| --- | --- | --- |
| **Lag** | Delays packets before forwarding them | Delay in milliseconds |
| **Drop** | Drops packets randomly | Drop probability |
| **Throttle** | Randomly drops packets within a timeframe | Probability, timeframe, drop throttled packets |
| **Duplicate** | Sends additional copies of a packet | Probability, copy count |
| **Out of order** | Reorders packets probabilistically | Probability |
| **Tamper** | Corrupts or modifies packet payloads | Probability |
| **Reset** | Converts eligible TCP packets into RST packets | Probability |
| **Bandwidth** | Limits throughput | KB/s limit |

## Platform Support

| Platform | Packet backend | Status |
| --- | --- | --- |
| Windows | WinDivert | Supported |
| Linux | NFQUEUE with netfilter netlink | Supported |
| macOS | Network Extension / PF | Not implemented |

The packet engine is in `crates/core`. Platform capture and reinjection live in `crates/backend`. The Tauri application and frontend are under `crates/app`.

## Safety and Privileges

Network impairment affects live traffic. Use it only on systems and networks you are authorized to test.

- **Windows:** run the application from an Administrator terminal. WinDivert requires elevated privileges and the matching kernel driver.
- **Linux:** bind the NFQUEUE socket as root or use `CAP_NET_ADMIN`. You must also create and remove the relevant Netfilter rule yourself.
- **macOS:** the unsupported backend deliberately rejects startup.

Stopping the application releases the packet backend and returns queued packets with the appropriate accept verdict where supported.

## Quick Start

### Prerequisites

- Rust toolchain with Cargo
- Node.js and npm
- Tauri CLI 2:

```sh
cargo install tauri-cli --version "^2"
```

Install the frontend dependencies:

```sh
cd crates/app/ui
npm install
cd ../../..
```

Run the desktop application:

```sh
cargo tauri dev
```

The Tauri development command starts Vite at `http://localhost:1420` and launches the desktop window.

### Windows

1. Install [WinDivert 2.2.2](https://github.com/basil00/WinDivert/releases).
2. Open the terminal as Administrator.
3. Start the application with `cargo tauri dev`.
4. Enter a WinDivert filter, for example `outbound and ip`, and select **Start**.

The `windivert` dependency enables vendoring by default, so the build obtains the DLL and import library. It also supports `WINDIVERT_PATH`, which may point to a directory containing:

- `WinDivert.dll`
- `WinDivert.lib`
- `WinDivert*.sys`

The `.sys` driver file must be next to the built executable. For development builds, copy the appropriate WinDivert DLL and `WinDivert64.sys` (or `WinDivert32.sys`) beside `target/debug/clumsy-rs.exe`.

If the Tauri CLI is not required, run the frontend and backend separately:

```sh
# Terminal 1
cd crates/app/ui
npm run dev

# Terminal 2
cargo run -p clumsy-rs
```

### Linux

The Linux backend listens on an NFQUEUE number. It does **not** create or remove firewall rules automatically.

Add a rule with `nftables`:

```sh
sudo nft add table inet clumsy
sudo nft add chain inet clumsy output '{ type filter hook output priority 0; }'
sudo nft add rule inet clumsy output queue num 0
```

Or add an `iptables` rule:

```sh
sudo iptables -t mangle -A OUTPUT -j NFQUEUE --queue-num 0
```

Start the application as root or with `CAP_NET_ADMIN`:

```sh
cargo tauri dev
```

Enter `0`, `queue=0`, or `nfqueue=0` in the filter field, then select **Start**. The default NFQUEUE number is `0`.

Remove the firewall rule after use:

```sh
sudo nft delete table inet clumsy
# or
sudo iptables -t mangle -D OUTPUT -j NFQUEUE --queue-num 0
```

No `libnetfilter_queue` development package is required; the backend communicates with the kernel through the netfilter netlink protocol and `libc`.

#### Linux Limitations

- The filter field selects the NFQUEUE number. It is not a WinDivert expression.
- Netfilter rules determine which traffic reaches the queue.
- Linux duplicate support cannot create visible packet copies because NFQUEUE accepts only one verdict per packet ID.
- `PREROUTING` and `INPUT` are inbound; `OUTPUT`, `POST_ROUTING`, and `FORWARD` are outbound. Attach separate rules to the input and output hooks for precise direction control.
- Tamper and Reset modifications are sent with `NFQA_PAYLOAD`; malformed or truncated packets may be rejected or dropped by the kernel.
- GSO frames above 65531 bytes and truncated packets (`NFQA_CAP_LEN`) are not specially handled.
- Leaving an NFQUEUE rule active while clumsy-rs is stopped can drop or stall traffic because no userspace verdict is being issued.

## Presets

Presets store:

- The active packet filter or queue number
- All module settings
- Enabled and direction settings for every module

Presets are saved as JSON files in the Tauri application configuration directory under `presets/`. Use the preset controls in the interface to save, load, or delete a named preset.

## Command-Line Options

The desktop executable accepts startup options:

```sh
clumsy-rs --filter <filter> --preset <name> --timeout <seconds>
```

Modules can be enabled or disabled during startup:

```sh
clumsy-rs --lag on --drop off --throttle on --duplicate off \
  --ood on --tamper off --reset on --bandwidth off
```

Supported module flags:

- `--lag`
- `--drop`
- `--throttle`
- `--duplicate`
- `--ood` or `--out_of_order`
- `--tamper`
- `--reset`
- `--bandwidth`

CLI module overrides take precedence over preset values. `--filter` overrides the preset filter or queue setting. `--timeout` schedules an automatic stop after the specified number of seconds.

## Project Structure

```text
crates/
├── core/        Shared packet, queue, pipeline, engine, and module logic
├── backend/     Windows and Linux packet-capture implementations
└── app/
    ├── src-tauri/  Tauri application, commands, CLI, and preset storage
    └── ui/         Vanilla JavaScript and CSS desktop interface
```

The core modules expose a common `Module` interface and can run independently of Tauri. The backend trait keeps packet capture, direction metadata, and reinjection separate from impairment logic.

## Build

Build the Rust workspace:

```sh
cargo build --workspace
```

Build the frontend:

```sh
cd crates/app/ui
npm run build
```

## Tests

Run the complete Rust test workspace:

```sh
cargo test --workspace
```

Core and pipeline tests do not require packet-capture privileges. Backend tests cover Linux netlink message encoding and decoding and the shared engine/backend interface. Live capture and reinjection should be validated on a host with elevated privileges and an isolated test network.

## macOS Status

macOS packet interception is not currently implemented. Supporting it would require a signed Network Extension or another platform-specific backend, entitlements, and distribution configuration. This remains a future milestone rather than an inferred supported configuration.

## Contributing

Contributions are welcome. Before submitting a change:

1. Run `cargo fmt --all -- --check`.
2. Run `cargo test --workspace`.
3. Build the frontend with `npm run build` from `crates/app/ui`.
4. Document platform-specific behavior and limitations for privileged backends.
