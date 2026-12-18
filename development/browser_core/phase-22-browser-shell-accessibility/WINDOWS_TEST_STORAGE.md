# Windows test storage

The owner requested a dedicated 320 GB Windows test area on the Linux host's
new 2 TB disk on 2026-10-12. The provisioned capacity is 320 GiB
(343,597,383,680 bytes), matching Windows' binary capacity display.

## Host and guest layout

- Host: `pb60g.bravotekcorp.cc`, existing ext4 `/data` on `/dev/sda1`.
- Image: `/data/vms/blueice-test-320g.qcow2`, created with `preallocation=falloc`.
  Initial allocation was 343,650,058,240 bytes. The live disk uses
  `discard=unmap`, so guest discard can release those physical blocks; this is
  not a permanent host-space reservation. A later observation recorded
  31,545,245,696 allocated bytes and 1,659,417,358,336 bytes free on `/data`.
  Windows still receives the full 320 GiB virtual capacity.
- VM: `omnisolve-winui-automation`, live and persistent VirtIO disk `vda`.
- Identity: serial `BLUEICE_TEST_320G`; Windows disk 2 was verified RAW, empty,
  exactly 320 GiB and neither the boot nor system disk before initialization.
- Volume: GPT/NTFS `B:`, label `BlueIceTests320`.
- VM configuration backup:
  `/data/vms/omnisolve-winui-automation.pre-blueice-test-320g-20261012.xml`.

SATA hot attachment was refused by libvirt. The existing VirtIO ISO's Windows 11
`viostor` driver was verified with a valid Microsoft hardware signature and
installed as `oem6.inf`. VirtIO attachment succeeded without rebooting the VM.
The existing system disk and X: data disk remain attached.

## Running subsequent builds and tests

Place the checkout under `B:\BlueIce\workspaces`. Use the repository wrapper:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File `
    B:\BlueIce\workspaces\blueice-downloads\scripts\test-with-windows-storage.ps1 `
    -Workspace B:\BlueIce\workspaces\blueice-downloads `
    cargo +1.96.0-x86_64-pc-windows-msvc test --workspace --no-fail-fast --locked
```

The wrapper verifies the dedicated NTFS volume and refuses a checkout on
another drive. It puts Cargo build products in that checkout's `target`, Cargo,
Rustup, NuGet and .NET CLI caches under `B:\BlueIce\cache`, and TEMP/TMP under
`B:\BlueIce\tmp`. It disables incremental and dev/test debug-cache growth and
requires 50 GiB free before starting. Its environment settings apply only to
the invoked process tree and are restored afterward.

The example's execution policy is scoped to that PowerShell process; it does
not change machine or user policy. Use the same wrapper for the validation
controller and interactive desktop helper so their descendants inherit the
same paths. Pinned toolchains and package caches are prepared on B:. The wrapper
passes actual Windows checks for binary temporary-file writes, Rust 1.96
execution, C: workspace refusal, child exit-code propagation and unchanged
parent environment. This does not establish full Rust or WinUI acceptance.

A separate probe ran as the logged-in `ephoton` user in desktop session 1 with
Limited privileges. Binary TEMP I/O on B: and Rust 1.96 execution passed; its
one-time owned task exited with zero and was removed. All five B: validation
scripts pass the guest's PowerShell parser. The controller and desktop helper
both use the storage wrapper so interactive descendants receive B: paths.

### Scheduled tests running as LocalSystem

Windows resolves native temporary paths for LocalSystem through `SystemTemp`.
Use a protected directory directly under B:. The wrapper checks the directory
and its parent before starting the command. The drive root must be owned by
LocalSystem or built-in Administrators and prevent other accounts from deleting
its children or gaining control of its permissions. Limited desktop tasks
continue to receive `TEMP` and `TMP` under `B:\BlueIce\tmp`.

For a new directory, run this once from elevated Windows PowerShell on the
dedicated test volume. If the directory already exists, inspect its owner and
permissions before reusing it.

```powershell
$systemTempPath = 'B:\BlueIceSystemTemp'
if (Test-Path -LiteralPath $systemTempPath) {
    throw 'Inspect the existing directory and permissions before reuse.'
}
$directorySecurity = [Security.AccessControl.DirectorySecurity]::new()
$directorySecurity.SetSecurityDescriptorSddlForm('O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)')
[IO.DirectoryInfo]::new($systemTempPath).Create($directorySecurity)
```

Set `$env:SystemTemp = 'B:\BlueIceSystemTemp'` in the LocalSystem task's
PowerShell process before invoking the wrapper. The child inherits that
setting. Verify the actual temporary path with a wrapped Rust child that calls
`std::env::temp_dir()` and creates a file there.

## Existing evidence and cleanup

Existing X: BlueIce directories are copied to `B:\BlueIce\archive\x-drive`,
with the verified Test262 corpus in `B:\BlueIce\corpora`. Robocopy inventory
checks and source-manifest SHA256 verification are recorded under
`B:\BlueIce\results`. Archive copies exclude directory junctions; the original
X: snapshots remain available, including their original absolute-path receipts.
New checkout corpus junctions must point to the B: corpus.

The C: inventory identified six old `C:\Windows\Temp\blueice-*` trees containing
no files and 3,355 empty descendant directories. Cleanup rechecked their exact
paths, non-reparse identities and file-free subtrees before removing all 3,361
directories. Earlier conservative refusals and the incorrect initial manifest
path remain recorded as failed preparation attempts.

The SYSTEM test toolchain directory's 1,181 files, totaling 4,641,719,366 bytes,
were individually compared with the B: copy using SHA256. The original C:
`.rustup` path now has a compatibility junction to `B:\BlueIce\cache\rustup`;
Rust 1.96 execution through the original path passed before the verified old
physical copy was removed. Every previously installed toolchain is retained.
The logged-in test owner has Modify permission within `B:\BlueIce` for desktop
test descendants. Other project data and global policy were not changed.

The final probe records C: with 6.75 GiB free and B: with 292.21 GiB free. The
original 4 GiB C: acceptance guard now passes without lowering it, rebooting
the VM or changing the system pagefile. The [storage receipt](artifacts/windows-test-storage-results.json)
records exact capacities, verification counts, hashes and actual commands.

## Same-source acceptance follow-up

The committed `83436f846` checkout on B: passed all 25 workspace package
format checks. Its first full acceptance attempt stopped during Clippy when
the budget scanner encountered a Cargo temporary directory that disappeared
during enumeration. That attempt remains in `acceptance-20261012`.

The corrected scanner tolerates only missing files/directories, and NTFS
delete-pending access errors whose exact path is subsequently proven absent.
Other errors still stop validation; B: 50 GiB, C: 4 GiB and target 24 GiB
limits are unchanged. An actual guest regression completed 2,117 scans during
1,370 directory replacements and separately verified permission-error
propagation. The corrected scripts also pass the guest PowerShell parser.

The separate `acceptance-20261012-retry1` attempt has passed workspace format
and strict workspace/all-target Clippy, complete all-target build and complete
Rust execution: 5,670 passed, zero failed and 64 ignored. Its initial WinUI
build selected the GNU toolchain via `+1.96.0`;
`build.ps1` now selects `+1.96.0-x86_64-pc-windows-msvc`. A separate follow-up
uses an explicitly pinned helper against the unchanged frozen Rust/C# source
and verifies all previously completed Rust receipt hashes before reuse. The tracked follow-up receipt retains
the original stop reason, helper source hash and regression evidence.

The final same-source acceptance has now passed: WinUI native build, five
actual-Core protocol cases and seven logged-in desktop cases. Both the
desktop task and complete bootstrap exit zero; source hashes and permanent
execution policies/toolchains are unchanged. The task, helpers, frontend and
Core are gone, and frame directories were removed by ordinary window close.
The final storage audit reports C: 6.75 GiB and B: 275.28 GiB free. See the
[complete receipt](artifacts/windows-83436f846-results.json). Later API
increments require separate complete acceptance.

## Current-source validation on 2026-10-13

The integrated `ec4217440` source is staged on B: with all 2,186 archived
files verified, including 1,902 program inputs. Its formatter covers 25
workspace packages and 495 targets, and strict workspace/all-target Clippy
passes. The first full build stopped when its target directory reached
25,933,694,145 bytes, exceeding the historical 24 GiB controller limit;
B: still had 287,138,021,376 bytes free and C: 7,248,465,920 bytes free.
That stopped attempt and its logs remain available.

The separate `acceptance-20261013-ec4217440-retry1` controller raises only
the target cap to 60 GiB for this 320 GiB volume. The B: 50 GiB and C: 4 GiB
free-space guards remain enforced. It verifies unchanged source and receipt
hashes before reusing the completed formatter and Clippy gates. The complete
all-target build exits zero. Full Rust execution subsequently ends with
5,764 passed, two GC failures and 64 ignored, stopping before WinUI; the
[failed receipt](artifacts/windows-ec4217440-failed-results.json) retains
source/log hash and idle-runtime verification. Corrected `504eeb924`
now passes fresh complete Windows acceptance: 5,770 Rust cases, zero failures
and 64 ignored across 516 groups, full formatter/strict Clippy/all-target
build, WinUI build, five protocol cases and seven actual logged-in desktop
cases. Task/bootstrap exit zero. The final read-only audit verifies 2,192
source files, the corpus junction/manifest, six gate logs and 56 formatter/UI
artifacts. No owned task or runtime remains; toolchains and persistent
execution policies are unchanged. See the [current complete receipt](artifacts/windows-504eeb924-results.json).
The final volume check reports C: 7,194,824,704 bytes (6.70 GiB) and B:
280,680,800,256 bytes (261.40 GiB) free. All caches and test temporary files
continue to use B:. Later Unix-test/macOS-UI-test/documentation changes do not
change the accepted production source.
