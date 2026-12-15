# Building and running on QNX 8.0

Host tests do not need the SDP. They are the check that the failsafe logic matches this tree:

```sh
cargo test --workspace
cargo run -p karate-qnx --bin karated -- --profile vitals
```

A host run prints `karated host simulator (not QNX)` and never creates `/dev/karate`. The Neutrino path below is what the timing claims refer to. This workspace was developed on a machine without `~/qnx800`, so the `qcc` objects are not linked here.

## 1. SDP and the QEMU target

1. Create a myQNX account and request the free non-commercial QNX Everywhere license for SDP 8.0.
2. Install QNX Software Center and add QNX Software Development Platform 8.0, normally to `~/qnx800`. Also install the SDP's host Rust package (`com.qnx.qnx800.host.linux.x86_64.rust`) and the QEMU quickstart image if you want the prebuilt target.
3. Source the environment in every shell that builds or boots the target:

```sh
source ~/qnx800/qnxsdp-env.sh
qcc -V
```

`qcc -V` should list `gcc_ntox86_64`.

4. Boot an x86_64 QEMU image. Either unpack the quickstart image and run `mkqnximage --run` from its directory, or build a small image:

```sh
mkdir -p ~/qnx-images/karate && cd ~/qnx-images/karate
mkqnximage --noprompt --type=qemu --arch=x86_64 --hostname=karate \
  --ssh-ident="$HOME/.ssh/id_ed25519.pub" --ram=2G
mkqnximage --noprompt --build
mkqnximage --run=-h
```

On SDP 8.0, `sshd` also needs `/usr/libexec/sshd-auth` copied into the IFS or ssh is refused. The usual fix, before the second `mkqnximage --build`, is:

```sh
echo '[perms=555] /usr/libexec/sshd-auth=usr/libexec/sshd-auth' >> local/snippets/ifs_files.custom
```

`mkqnximage --run` needs the QNX bridge (`qemu/net.sh` as root) and KVM membership. Confirm the guest:

```sh
ssh root@172.31.1.11 uname -a
```

The address may differ if you passed `--ip`. The quickstart image often uses another address; use the one `mkqnximage` prints.

## 2. Rust

QNX's `rustc` knows `--target x86_64-pc-nto-qnx800`. Cargo is often the upstream cargo of that same compiler version, with `RUSTC` pointed at the SDP compiler. After sourcing the SDP env:

```sh
rustc --version
command -v rustc
```

If that `rustc` is the SDP compiler and `cargo` is missing, install the matching rustup toolchain (the version string from `rustc --version`, without the `-dev` suffix if rustup has no dev build) and build with the SDP compiler selected:

```sh
export RUSTC="$(command -v rustc)"
cargo build --target x86_64-pc-nto-qnx800 -p karate-qnx
```

`build.rs` runs `qcc -Vgcc_ntox86_64` on `crates/karate-qnx/native/qnx_support.c` and archives it for the link. `qcc` must be on `PATH`, which `qnxsdp-env.sh` provides. AArch64 uses `gcc_ntoaarch64le` the same way; the demo path is x86_64 QEMU.

The native file is the part that has to include Neutrino headers: `SIGEV_PULSE_INIT`, `ClockCycles`, `SYSPAGE_ENTRY(qtime)`, `PTHREAD_PRIO_INHERIT`, `SchedSet`, and `resmgr_attach`. The Rust control thread calls that `ClockCycles` wrapper around every fast cycle and sends the alert with `MsgSendPulse`.

## 3. On the target

Copy the binaries to the guest and run them as root (attaching `/dev/karate` requires it):

```sh
scp target/x86_64-pc-nto-qnx800/debug/karated \
    target/x86_64-pc-nto-qnx800/debug/karate-ctl \
    root@172.31.1.11:/tmp/
ssh root@172.31.1.11 'cd /tmp && /tmp/karated --profile vitals'
```

In another shell:

```sh
ssh root@172.31.1.11 'cat /dev/karate; /tmp/karate-ctl status'
```

`tools/demo.sh` is meant to run on the guest, with the binaries in the current directory or in `KARATE_BIN`:

```sh
scp tools/demo.sh root@172.31.1.11:/tmp/
ssh root@172.31.1.11 'cd /tmp && KARATE_BIN=/tmp sh demo.sh vitals'
```

What a good run shows:

- Before the injected stall, `misses=0` while `karate-ctl load 3` spins at priority 10
- After `fault stall`, `state=Failsafe` and `misses=1`
- The control process logs `karate alert -> Failsafe` from the priority-50 thread
- After `reset`, `state=Normal`

For the infusion profile, `sh demo.sh infusion` uses the same stall. `karate-ctl fault occlusion` is the plant fault: command goes to `0.00` ml/h and stays there until reset.

## 4. What is not claimed

The host simulator does not measure Neutrino scheduling. A zero miss count on Linux only means the state machine treated the scripted elapsed time as on time. Record the QEMU demo for the timing claim.
