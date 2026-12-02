# Dot-source from PowerShell: . ./tools/windows-env.ps1
# Changes only the current process environment; no global PATH or rustup setup.
$netscopeRoot = Split-Path -Parent $PSScriptRoot
$netscopeRust = Join-Path $netscopeRoot '.tools/rust/toolchain/bin'
$netscopeMingw = Join-Path $netscopeRoot '.tools/rust/w64devkit/bin'
foreach ($netscopeTool in @("$netscopeRust/rustc.exe", "$netscopeRust/cargo.exe", "$netscopeMingw/gcc.exe")) {
    if (-not (Test-Path -LiteralPath $netscopeTool)) {
        throw "Missing local tool: $netscopeTool. See docs/HERRAMIENTAS.md."
    }
}
$env:CARGO_HOME = Join-Path $netscopeRoot '.tools/rust/cargo'
$env:PATH = "$netscopeRust;$netscopeMingw;$env:PATH"
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = Join-Path $netscopeMingw 'gcc.exe'
$env:CC_x86_64_pc_windows_gnu = $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER
$env:AR_x86_64_pc_windows_gnu = Join-Path $netscopeMingw 'ar.exe'
# Use the CRT/import and unwind libraries bundled with this GNU Rust toolchain.
$env:RUSTFLAGS = '-C link-self-contained=yes'
