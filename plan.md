# clumsy-rs — Technical Architecture & Development Roadmap

> **Project Goal:** Build a cross-platform network impairment tool inspired by [clumsy](https://github.com/jagt/clumsy), using a Rust-based core engine and a Tauri-powered desktop interface.

## 1. Understanding the Original clumsy Project

### 1.1 What Is clumsy?

Clumsy is a Windows-only network impairment tool that allows developers to simulate unreliable network conditions.

It works by:

1. Capturing live network packets.
2. Applying different network impairments to captured packets.
3. Modifying, delaying, duplicating, or dropping packets.
4. Reinserting the processed packets into the network stack.

This makes it useful for testing how applications behave under unstable network conditions.

### 1.2 Existing Technology Stack

| Component                | Technology          | Responsibility                                 |
| ------------------------ | ------------------- | ---------------------------------------------- |
| Core engine              | C                   | Packet processing and network impairment logic |
| Packet capture/injection | WinDivert           | Capturing and reinjecting network packets      |
| Desktop UI               | IUP                 | Native desktop interface                       |
| Build system             | build.zig / Premake | Project compilation and build configuration    |
| Configuration            | config.txt          | Filter presets and configuration               |

### 1.3 Core Architecture

The original project follows a modular architecture.

Each impairment module implements a common interface containing:

| Interface Member        | Responsibility                         |
| ----------------------- | -------------------------------------- |
| `displayName`           | Human-readable module name             |
| `enabled`               | Indicates whether the module is active |
| `setupUI()`             | Initializes the module's UI controls   |
| `startUp()`             | Initializes module state               |
| `closeDown(head, tail)` | Cleans up module resources             |
| `process(head, tail)`   | Processes or modifies the packet list  |

### 1.4 Processing Modules

The original clumsy engine contains eight modules, executed in a fixed order.

| Execution Order | Module             | Primary Responsibility                       |
| --------------- | ------------------ | -------------------------------------------- |
| 1               | Lag                | Delays packets before releasing them         |
| 2               | Drop               | Drops packets based on configured conditions |
| 3               | Throttle           | Limits packet transmission rate              |
| 4               | Duplicate          | Creates duplicate packets                    |
| 5               | Out-of-Order (OOD) | Changes packet delivery order                |
| 6               | Tamper             | Modifies packet contents                     |
| 7               | Reset              | Simulates connection reset conditions        |
| 8               | Bandwidth          | Simulates bandwidth limitations              |

**Important:** Module execution order is significant because multiple impairments may affect the same packet.

### 1.5 Packet Data Model

The original implementation uses an intrusive doubly linked list to manage packets.

Each packet node contains:

- Packet bytes.
- WinDivert address metadata.
- Packet timestamp.
- Pointers to the previous and next packet nodes.

The packet list is shared between the packet capture and processing logic.

### 1.6 Runtime Architecture

The runtime implementation is primarily located in `src/divert.c`.

Its workflow is:

1. Open a WinDivert handle using a configured filter string.
2. Start a packet-reading loop.
3. Capture incoming packets and insert them into the packet list.
4. Run a clock loop protected by a mutex.
5. Execute `divertConsumeStep()`.
6. Process packets through each enabled module.
7. Send the remaining packets back through WinDivert.
8. Start or stop the handle and associated threads through the UI.

### 1.7 User Interface

The original UI, implemented in `src/main.c`, provides:

- Packet filter input.
- Preset dropdown loaded from `config.txt`.
- Start and Stop controls.
- Individual impairment module controls.
- Status text and state indicator.
- Command-line configuration support, such as `--drop on`.
- Optional execution timeout.

### 1.8 Module Implementation Pattern

Modules are self-contained and maintain their own configuration and internal state.

For example:

| Module | Implementation Behavior                                      |
| ------ | ------------------------------------------------------------ |
| Drop   | Removes and frees packet nodes from the queue                |
| Lag    | Buffers packets and releases them when their scheduled timestamps are reached |

This modular design is worth preserving in the Rust implementation.

## 2. Project Vision: clumsy-rs

### 2.1 Objective

Develop `clumsy-rs`, a modern cross-platform alternative to clumsy with:

- A Rust-based packet processing engine.
- A Tauri-based desktop interface.
- Modular network impairment functionality.
- Platform-specific packet capture backends.
- Configurable network profiles and presets.
- Real-time packet statistics.

### 2.2 Target Technology Stack

| Component            | Proposed Technology                                 |
| -------------------- | --------------------------------------------------- |
| Core engine          | Rust                                                |
| Desktop framework    | Tauri                                               |
| Frontend             | Web technologies (HTML, CSS, JavaScript/TypeScript) |
| Packet queue         | `VecDeque`                                          |
| Serialization        | Serde                                               |
| Configuration format | TOML / JSON                                         |
| Asynchronous runtime | Tokio or standard Rust threads                      |
| Windows backend      | WinDivert                                           |
| Linux backend        | Netfilter Queue (NFQUEUE)                           |
| macOS backend        | Network Extension / PF                              |
| Error handling       | thiserror / anyhow                                  |
| Testing              | Rust unit and integration tests                     |

### 2.3 Cross-Platform Reality Check

**Packet capture is operating-system-specific.**

Tauri provides a cross-platform desktop UI, but it does not provide a universal packet capture or injection mechanism.

Each operating system requires its own backend implementation.

| Platform | Backend                | Complexity  | Priority    |
| -------- | ---------------------- | ----------- | ----------- |
| Windows  | WinDivert              | Medium      | Phase 1     |
| Linux    | NFQUEUE                | Medium–High | Phase 3     |
| macOS    | Network Extension / PF | High        | Later phase |

The architecture must account for these differences from the beginning.

Otherwise, cross-platform support could become a major architectural limitation later.

## 3. Proposed System Architecture

The Rust implementation should preserve the modular architecture of the original clumsy project while introducing stronger type safety, ownership management, and separation of concerns.

### 3.1 Project Directory Structure

```
clumsy-rs/
│
├── crates/
│   │
│   ├── core/
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── packet.rs
│   │   │   ├── queue.rs
│   │   │   ├── module.rs
│   │   │   ├── pipeline.rs
│   │   │   ├── preset.rs
│   │   │   └── stats.rs
│   │   │
│   │   └── Cargo.toml
│   │
│   ├── backend/
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── windows/
│   │   │   ├── linux/
│   │   │   └── macos/
│   │   │
│   │   └── Cargo.toml
│   │
│   └── app/
│       ├── src-tauri/
│       │   ├── src/
│       │   └── Cargo.toml
│       │
│       └── ui/
│           ├── src/
│           ├── public/
│           └── package.json
│
├── tests/
│   ├── integration/
│   └── fixtures/
│
├── Cargo.toml
└── README.md
```

### 3.2 Core Engine (`crates/core`)

The core crate contains all platform-independent packet processing logic.

It must not depend on Tauri, WinDivert, or operating-system-specific APIs.

| File          | Responsibility                                               |
| ------------- | ------------------------------------------------------------ |
| `packet.rs`   | Defines the packet structure, including ID, bytes, metadata, direction, timestamp, and flow information |
| `queue.rs`    | Implements the packet queue using `VecDeque`                 |
| `module.rs`   | Defines the common `Module` trait                            |
| `pipeline.rs` | Manages the ordered execution of enabled impairment modules  |
| `preset.rs`   | Loads and saves network profiles and module configurations   |
| `stats.rs`    | Tracks packet statistics, including received, dropped, delayed, and processed packets |

#### Proposed Packet Model

```
pub struct Packet {
    pub id: u64,
    pub bytes: Vec<u8>,
    pub meta: PacketMetadata,
}

pub struct PacketMetadata {
    pub direction: Direction,
    pub timestamp: std::time::Instant,
}
```

Additional metadata, such as flow information and backend-specific packet attributes, can be introduced as the implementation evolves.

#### Proposed Module Trait

```
pub trait Module {
    fn name(&self) -> &str;

    fn enabled(&self) -> bool;

    fn start(&mut self);

    fn stop(&mut self);

    fn process(
        &mut self,
        queue: &mut PacketQueue,
        ctx: &Context,
    );
}
```

Each impairment module will implement this trait.

This provides a consistent interface while allowing individual modules to maintain their own state and configuration.

### 3.3 Packet Backend (`crates/backend`)

The backend layer handles operating-system-specific packet capture and injection.

#### Proposed Backend Interface

```
pub trait PacketBackend {
    fn open(&mut self, filter: &str) -> Result<(), BackendError>;

    fn recv(&mut self) -> Result<Option<Packet>, BackendError>;

    fn send(&mut self, packet: Packet) -> Result<(), BackendError>;

    fn close(&mut self) -> Result<(), BackendError>;
}
```

#### Backend Implementations

| Backend | Technology             | Responsibility                                        |
| ------- | ---------------------- | ----------------------------------------------------- |
| Windows | WinDivert              | Packet capture and reinjection                        |
| Linux   | NFQUEUE                | Packet interception and reinjection through Netfilter |
| macOS   | Network Extension / PF | Platform-specific packet interception and forwarding  |

The backend interface should hide platform-specific implementation details from the core engine.

Platform selection can be handled using Rust conditional compilation (`cfg` attributes) and Cargo features.

### 3.4 Desktop Application (`crates/app`)

The desktop application will use Tauri as the UI framework.

It will be divided into two main components.

**Backend:** `**src-tauri/**`

Responsible for:

- Starting the packet processing engine.
- Stopping the engine.
- Configuring individual modules.
- Loading available presets.
- Saving network profiles.
- Emitting real-time statistics to the frontend.

Proposed Tauri commands:

| Command               | Responsibility                       |
| --------------------- | ------------------------------------ |
| `start(filter)`       | Starts packet capture and processing |
| `stop()`              | Stops the engine                     |
| `set_module(config)`  | Updates module configuration         |
| `list_presets()`      | Returns available presets            |
| `save_preset(config)` | Saves a network profile              |
| `get_stats()`         | Retrieves current statistics         |

**Frontend:** `**ui/**`

Responsible for:

- Filter configuration.
- Preset selection.
- Module configuration.
- Start/Stop controls.
- Live packet statistics.
- Application status indicators.

The frontend should communicate with the Rust engine exclusively through Tauri commands and events.

## 4. Engine Processing Workflow

The new engine should preserve the processing behavior of the original `divert.c` implementation.

However, Rust's ownership model provides an opportunity to simplify packet management.

### 4.1 Proposed Execution Flow

```
          Operating System
                 |
                 v
        Platform Packet Backend
                 |
                 v
           Receive Packet
                 |
                 v
           Packet Queue
                 |
                 v
          Processing Pipeline
                 |
                 v
       +----------------------+
       | 1. Lag               |
       | 2. Drop              |
       | 3. Throttle          |
       | 4. Duplicate         |
       | 5. Out-of-Order      |
       | 6. Tamper            |
       | 7. Reset             |
       | 8. Bandwidth         |
       +----------------------+
                 |
                 v
        Processed Packet Queue
                 |
                 v
          Send Remaining
                 |
                 v
          Operating System
```

### 4.2 Threading and Ownership Strategy

Instead of using a shared mutex-protected linked list, the Rust implementation should initially use a single-owner queue model.

Recommended approach:

1. A backend task receives packets.
2. Received packets are passed through channels.
3. A dedicated engine task owns the packet queue.
4. The pipeline processes packets in the defined order.
5. Packets ready for transmission are passed to the backend.
6. The backend sends the remaining packets.

This reduces shared mutable state and makes packet ownership easier to reason about.

**Important implementation detail:** Delayed packets must remain available to the pipeline until their release time. Therefore, the design should distinguish between packets ready for transmission and packets still being held by impairment modules.

## 5. Module Implementation Strategy

The first objective is to achieve functional parity with the original eight clumsy modules.

Each module should be implemented as an independent Rust struct.

### 5.1 Module Configuration

Each module should support relevant configuration options:

- Enabled/disabled state.
- Processing probability or chance.
- Inbound/outbound direction.
- Module-specific parameters.
- Internal state where required.

Typed configuration structures should replace the original C static variables.

### 5.2 Module Migration Plan

| Module       | Required Behavior                    | Implementation Priority |
| ------------ | ------------------------------------ | ----------------------- |
| Lag          | Delay packets using timestamps       | High                    |
| Drop         | Remove selected packets              | High                    |
| Throttle     | Restrict packet processing rate      | High                    |
| Duplicate    | Duplicate selected packets           | Medium                  |
| Out-of-Order | Reorder packet delivery              | Medium                  |
| Tamper       | Modify packet data                   | Medium                  |
| Reset        | Simulate connection reset conditions | Medium                  |
| Bandwidth    | Enforce bandwidth restrictions       | Medium                  |

### 5.3 Implementation Principles

- Keep each module independent.
- Avoid platform-specific code inside modules.
- Use typed configuration structures.
- Make module processing deterministic where possible for testing.
- Preserve the original fixed execution order.
- Ensure packet ownership and cleanup are handled safely.
- Track statistics for each module.

## 6. Presets and Configuration Management

The original clumsy project uses a simple `name: filter` configuration format.

The Rust implementation should extend this concept to support complete network profiles.

### 6.1 Proposed Configuration Format

Use TOML or JSON with Serde for serialization and deserialization.

Example TOML configuration:

```
name = "High Latency Test"
filter = "outbound"

[modules.lag]
enabled = true
delay_ms = 300

[modules.drop]
enabled = false
chance = 10

[modules.throttle]
enabled = true
rate = 50
```

### 6.2 Preset Features

| Feature         | Description                                             |
| --------------- | ------------------------------------------------------- |
| Load preset     | Load a previously saved configuration                   |
| Save preset     | Save the current filter and module settings             |
| Edit preset     | Modify an existing profile                              |
| Delete preset   | Remove an existing profile                              |
| Default presets | Provide commonly used network impairment configurations |

This will make configuration management more flexible than the original filter-only preset system.

## 7. Phased Development Roadmap

Development should proceed in clearly defined phases.

The priority is to establish a working Windows implementation before expanding to additional operating systems.

### Phase 1 — MVP: Windows Implementation

<badge color="success">Highest priority</badge>

**Objective:** Build a functional Rust implementation that reproduces the essential behavior of clumsy.

#### Core Engine

- Implement `Packet` and `PacketQueue`.
- Define the `Module` trait.
- Implement the processing pipeline.
- Implement the first three modules:
  - Drop
  - Lag
  - Throttle

#### Windows Backend

- Integrate WinDivert.
- Implement packet capture.
- Implement packet reinjection.
- Support filter strings.
- Handle backend startup and shutdown.

#### Tauri UI

- Filter input field.
- Start/Stop controls.
- Module enable/disable toggles.
- Module-specific configuration controls.
- Basic status indicators.
- Tauri commands and event communication.

#### Completion Criteria

- Packets can be captured and processed.
- The first three modules work correctly.
- The application can start and stop reliably.
- The same filter and equivalent settings produce behavior comparable to clumsy.

### Phase 2 — Full Functional Parity

**Objective:** Implement all eight original impairment modules.

Tasks:

- Implement Duplicate.
- Implement Out-of-Order.
- Implement Tamper.
- Implement Reset.
- Implement Bandwidth.
- Complete module configuration support.
- Implement preset loading and saving.
- Add CLI argument support.
- Implement Windows administrator privilege checks.
- Improve startup and shutdown handling.

**Completion Criteria:** All eight modules are functional, configurable, and integrated into the processing pipeline.

### Phase 3 — Cross-Platform Backend Support

**Objective:** Expand the engine to support additional operating systems.

| Platform | Implementation         | Notes                                                        |
| -------- | ---------------------- | ------------------------------------------------------------ |
| Windows  | WinDivert              | Existing MVP backend                                         |
| Linux    | NFQUEUE                | Requires appropriate Netfilter configuration and privileges  |
| macOS    | Network Extension / PF | Requires additional investigation into platform restrictions and entitlements |

Tasks:

- Finalize the backend abstraction.
- Implement the Linux backend.
- Add platform-specific build configuration.
- Test packet capture and reinjection on each supported platform.
- Document platform limitations.

**macOS should remain a separate future milestone** until its capture mechanism, entitlements, and distribution requirements have been validated.

**Completion Criteria:** The same core engine and module logic can operate with different supported platform backends.

### Phase 4 — Enhanced UI and Additional Features

**Objective:** Improve usability and introduce advanced configuration features.

| Feature                | Description                                                  | Priority |
| ---------------------- | ------------------------------------------------------------ | -------- |
| Real-time statistics   | Display packets per second, dropped packets, and delayed packets | High     |
| Statistics graphs      | Visualize network impairment over time                       | High     |
| Profile management     | Save and load complete network configurations                | High     |
| Filter builder         | Provide common presets and validated raw filter input        | Medium   |
| Pipeline visualization | Display the fixed module execution order                     | Medium   |
| Reset to defaults      | Restore default module configurations                        | Medium   |
| Per-process capture    | Investigate process-level packet filtering                   | Low      |

Per-process capture should be treated as an experimental feature because its implementation differs significantly across operating systems.

### Phase 5 — Testing and Hardening

**Objective:** Improve reliability, correctness, and release readiness.

#### Testing

- Unit tests for individual modules.
- Packet queue tests.
- Pipeline ordering tests.
- Preset serialization and deserialization tests.
- Backend lifecycle tests.
- Integration tests using a local loopback echo application.

#### Reliability

- Validate packet ownership and lifecycle management.
- Test engine startup and shutdown.
- Handle backend errors.
- Prevent deadlocks and resource leaks.
- Validate invalid filter configurations.
- Test sustained packet processing.

#### Release Preparation

- Configure Tauri application bundling.
- Prepare platform-specific release builds.
- Document installation requirements.
- Document administrator/root privileges.
- Create user-facing documentation.
- Establish versioning and release procedures.

**Completion Criteria:** The application is stable, tested, documented, and ready for distribution on supported platforms.

## 8. Rust Learning Roadmap

The project can also serve as a practical Rust learning path.

Instead of learning Rust entirely through isolated exercises, each week introduces concepts that are directly required by the implementation.

| Week | Focus Area                   | Rust Concepts                                                | Practical Deliverable                                       |
| ---- | ---------------------------- | ------------------------------------------------------------ | ----------------------------------------------------------- |
| 1    | Rust fundamentals            | Ownership, borrowing, structs, enums, `Result`, `Option`, modules, crates | Small CLI application that reads and parses preset files    |
| 2    | Traits and data modeling     | Traits, generics, collections, unit testing                  | Implement `Module` trait and an in-memory Drop module       |
| 3    | Concurrency and architecture | Threads, channels, Tokio, `Arc`, `Mutex`, error handling     | Build a receive → pipeline → send loop using a fake backend |
| 4    | OS integration               | FFI, unsafe Rust, system APIs, platform-specific compilation | Integrate WinDivert through bindings or a suitable crate    |
| 5    | Desktop application          | Tauri commands, events, state management, frontend integration | Build a functional desktop UI connected to the Rust engine  |

### 8.1 Recommended Learning Resources

| Resource                                                     | Purpose                                                      |
| ------------------------------------------------------------ | ------------------------------------------------------------ |
| [The Rust Programming Language (The Rust Book)](https://doc.rust-lang.org/book/) | Learn ownership, borrowing, error handling, traits, and project organization |
| [Rust by Example](https://doc.rust-lang.org/rust-by-example/) | Learn Rust syntax and practical programming patterns         |
| [The Rust Standard Library](https://doc.rust-lang.org/std/)  | Understand collections, concurrency primitives, and standard APIs |
| [The Cargo Book](https://doc.rust-lang.org/cargo/)           | Learn package management and workspace organization          |
| [Tauri Documentation](https://tauri.app/)                    | Learn desktop application development                        |

### 8.2 Recommended Learning Strategy

Follow one important rule throughout development:

**Keep the core engine independent of the operating system and desktop UI.**

This allows the core functionality to be tested using:

```
cargo test
```

You should be able to test packet processing, module behavior, and pipeline execution without requiring WinDivert, Tauri, or actual network traffic.

## 9. Technical Risks and Considerations

Several technical challenges should be considered before and during implementation.

| Risk                 | Description                                                  | Recommended Approach                                     |
| -------------------- | ------------------------------------------------------------ | -------------------------------------------------------- |
| macOS packet capture | Platform restrictions and Network Extension entitlements may complicate implementation | Investigate separately after Windows and Linux support   |
| Backend differences  | Packet capture and injection APIs differ across operating systems | Maintain a stable backend abstraction                    |
| Rust FFI             | WinDivert integration may require unsafe code and native bindings | Isolate unsafe code inside the Windows backend           |
| Packet ownership     | Incorrect ownership handling can cause packet loss or lifecycle issues | Use Rust ownership and a single-owner queue              |
| Concurrency          | Shared mutable state can introduce deadlocks and race conditions | Prefer channels and clear ownership boundaries           |
| Module ordering      | Different execution orders can change network impairment behavior | Preserve the original fixed pipeline order               |
| Crate maintenance    | External bindings may change or become unmaintained          | Evaluate crate maintenance before selecting dependencies |
| Privileges           | Packet capture and reinjection generally require elevated permissions | Implement platform-specific privilege checks             |
| Performance          | Packet processing introduces overhead and potential queue buildup | Benchmark processing throughput and queue latency        |

### 9.1 Dependency Selection

The following libraries and technologies should be evaluated during implementation:

| Dependency / Technology   | Intended Usage                       |
| ------------------------- | ------------------------------------ |
| Serde                     | Serialization and deserialization    |
| TOML / JSON               | Preset configuration                 |
| Tokio or standard threads | Concurrency and runtime execution    |
| thiserror                 | Structured library errors            |
| anyhow                    | Application-level error handling     |
| WinDivert bindings        | Windows packet capture and injection |
| NFQUEUE bindings          | Linux packet interception            |

Exact crate versions should be selected when development begins, based on compatibility, maintenance, and platform support.

## 10. Definition of Success

The project will be considered successful when the following objectives are achieved.

### Functional Requirements

- Rust-based packet processing engine.
- Tauri desktop interface.
- Windows packet capture and reinjection.
- All eight original impairment modules.
- Configurable packet filtering.
- Complete preset management.
- Real-time packet statistics.
- Reliable application startup and shutdown.

### Cross-Platform Requirements

- Windows backend implemented.
- Linux backend implemented.
- macOS feasibility and entitlement requirements documented.
- Shared core engine across supported platforms.
- Platform-specific backend isolation.

### Quality Requirements

- Unit tests for all impairment modules.
- Pipeline execution tests.
- Integration tests.
- Error handling and resource cleanup.
- Release packaging.
- Installation and usage documentation.

## 11. Final Development Strategy

The most important architectural decision is to separate the packet processing engine from the platform-specific packet capture implementations.

The recommended development sequence is:

1. **Understand the original clumsy architecture.**
2. **Build the Rust core engine.**
3. **Implement the first three impairment modules.**
4. **Integrate WinDivert and establish a working Windows MVP.**
5. **Connect the engine to the Tauri desktop interface.**
6. **Port the remaining five modules.**
7. **Introduce configuration profiles and statistics.**
8. **Implement Linux packet capture support.**
9. **Investigate macOS support separately.**
10. **Complete testing, optimization, and release packaging.**

### Final Recommendation

Do not attempt to build all three operating-system backends simultaneously.

Start with Windows and establish functional parity with the original clumsy application. Once the core engine and module interfaces are stable, expand to Linux and investigate macOS separately.

This approach minimizes architectural risk, provides a working product early, and creates a maintainable foundation for a genuinely cross-platform network impairment tool.

**Core principle: One shared Rust engine, multiple platform-specific packet backends, and one cross-platform Tauri interface.**

Clarify the queue ownership modelAlign the roadmap with its priorities