use crate::{adapters::Family, research, storage, tools::Tools};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

fn sandbox(tools: &Tools) -> Result<Command, String> {
    let mut command = Command::new(tools.require("bwrap", "Running the offline build sandbox")?);
    command.env_clear().env("PATH", tools.path_env()).args([
        "--unshare-all",
        "--die-with-parent",
        "--new-session",
        "--cap-drop",
        "ALL",
        "--clearenv",
        "--ro-bind",
        "/usr",
        "/usr",
        "--symlink",
        "usr/bin",
        "/bin",
        "--symlink",
        "usr/lib",
        "/lib",
        "--symlink",
        "usr/lib",
        "/lib64",
        "--proc",
        "/proc",
        "--dev",
        "/dev",
        "--tmpfs",
        "/tmp",
        "--dir",
        "/home/build",
        "--setenv",
        "HOME",
        "/home/build",
        "--setenv",
        "PATH",
        "/tools/bin:/usr/bin",
        "--setenv",
        "LANG",
        "C.UTF-8",
    ]);
    command.stdin(Stdio::null());
    Ok(command)
}

fn run(tools: &Tools, name: &str, command: Command, log: &File, limit: u32) -> Result<(), String> {
    let mut timeout = Command::new(tools.require("systemd-run", "Limiting the offline build")?);
    let timeout_tool = tools.require("timeout", "Limiting the offline build")?;
    let prlimit = tools.require("prlimit", "Limiting the offline build")?;
    let runtime = crate::session::runtime_dir();
    timeout.args([
        "--user",
        "--scope",
        "--collect",
        "-q",
        "-p",
        "MemoryHigh=6G",
        "-p",
        "MemoryMax=8G",
        "-p",
        "MemorySwapMax=0",
        "-p",
        "TasksMax=128",
        "-p",
        "CPUQuota=200%",
        "--",
    ]);
    timeout.arg(&timeout_tool);
    timeout
        .env_clear()
        .env("PATH", tools.path_env())
        .env("XDG_RUNTIME_DIR", &runtime)
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={}/bus", runtime.display()),
        )
        .args(["--kill-after=8s", &format!("{limit}s")]);
    timeout.arg(prlimit).args(["--fsize=536870912", "--"]);
    timeout.arg(command.get_program()).args(command.get_args());
    let stdout = log.try_clone().map_err(|error| error.to_string())?;
    let stderr = log.try_clone().map_err(|error| error.to_string())?;
    let status = timeout
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(stderr)
        .status()
        .map_err(|error| format!("{name}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{name} exited with {status}. See the build log."))
    }
}

pub fn build(
    family: Family,
    revision: &str,
    data: &Path,
    games: &Path,
    tools: &Tools,
) -> Result<research::Candidate, String> {
    let (_, group) = research::update_group(family, data)?;
    let _lock =
        storage::lock(&group.join("updates.lock")).map_err(|_| "The update workspace is busy")?;
    let (_, archive) = research::verified_archive(&group, revision)?;
    let workspace = storage::checked_dir(&group, Path::new(revision))
        .map_err(|_| "Prepare the build workspace first")?;
    let output =
        storage::checked_dir(&workspace, Path::new("output")).map_err(|error| error.to_string())?;
    let mut log = tempfile::NamedTempFile::new_in(&workspace).map_err(|error| error.to_string())?;
    let result = if family == Family::Mock {
        writeln!(
            log,
            "Synthetic build: generated a PE header fixture without running a compiler."
        )
        .map_err(|error| error.to_string())?;
        publish(&output, &research::mock_executable())
    } else {
        compile(
            family,
            games,
            &archive,
            &workspace,
            &output,
            log.as_file(),
            tools,
        )
    };
    log.persist(workspace.join("build.log"))
        .map_err(|error| error.to_string())?;
    result?;
    research::inspect_executable(&output.join("runtime.exe"), revision)
}

fn publish(output: &Path, content: &[u8]) -> Result<(), String> {
    let mut candidate =
        tempfile::NamedTempFile::new_in(output).map_err(|error| error.to_string())?;
    candidate
        .write_all(content)
        .and_then(|_| candidate.as_file().sync_all())
        .map_err(|error| error.to_string())?;
    candidate
        .persist(output.join("runtime.exe"))
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn compile(
    family: Family,
    games: &Path,
    archive: &Path,
    workspace: &Path,
    output: &Path,
    log: &File,
    tools: &Tools,
) -> Result<(), String> {
    let (pkg, cache_relative) = match family {
        Family::Cnf => ("larp", "cnf-eval/build"),
        Family::Victory => ("victory", "victory-xmem-build-97c995c"),
        Family::Mock => unreachable!(),
    };
    let cache = storage::checked_dir(games, Path::new(cache_relative))
        .map_err(|_| "Offline build cache is missing")?;
    let registry = storage::checked_dir(&cache, Path::new("cargo/registry"))
        .map_err(|_| "Offline Cargo registry is missing")?;
    let xwin = storage::checked_dir(&cache, Path::new("xwin-cache"))
        .map_err(|_| "Offline Windows SDK is missing")?;
    let build_tools = storage::checked_dir(games, Path::new("cnf-eval/tools"))
        .map_err(|_| "Reviewed cargo-xwin and DXC tools are missing")?;
    let rustup = storage::checked_dir(games, Path::new("victory-xmem-build-97c995c/rustup"))
        .map_err(|_| "Pinned cross toolchain is missing")?;
    let scratch = tempfile::tempdir_in(workspace).map_err(|error| error.to_string())?;
    let source = scratch.path().join("source");
    let target = scratch.path().join("target");
    let home = scratch.path().join("cargo");
    for path in [&source, &target, &home] {
        storage::private_dir(path).map_err(|error| error.to_string())?;
    }
    let mut extract = sandbox(tools)?;
    extract
        .arg("--ro-bind")
        .arg(archive)
        .arg("/archive")
        .arg("--bind")
        .arg(&source)
        .arg("/src")
        .args(["--chdir", "/src", "--"])
        .arg(tools.require("bsdtar", "Extracting the source archive")?)
        .args([
            "-xf",
            "/archive",
            "--strip-components",
            "1",
            "--no-same-owner",
            "--no-same-permissions",
        ]);
    run(tools, "Source extraction", extract, log, 90)?;
    storage::regular_file(&source.join("Cargo.lock"))
        .map_err(|_| "Source archive does not contain a regular Cargo.lock")?;
    let mut cargo = sandbox(tools)?;
    cargo
        .arg("--ro-bind")
        .arg(&source)
        .arg("/src")
        .arg("--bind")
        .arg(&target)
        .arg("/target")
        .arg("--bind")
        .arg(&home)
        .arg("/cargo")
        .arg("--ro-bind")
        .arg(&registry)
        .arg("/cargo/registry")
        .arg("--ro-bind")
        .arg(&xwin)
        .arg("/xwin")
        .arg("--ro-bind")
        .arg(&build_tools)
        .arg("/tools")
        .arg("--ro-bind")
        .arg(&rustup)
        .arg("/rustup")
        .args([
            "--setenv",
            "CARGO_HOME",
            "/cargo",
            "--setenv",
            "CARGO_TARGET_DIR",
            "/target",
            "--setenv",
            "CARGO_NET_OFFLINE",
            "true",
            "--setenv",
            "RUSTUP_HOME",
            "/rustup",
            "--setenv",
            "RUSTUP_TOOLCHAIN",
            "1.98.1-x86_64-unknown-linux-gnu",
            "--setenv",
            "XWIN_CACHE_DIR",
            "/xwin",
            "--setenv",
            "DXC",
            "/tools/dxc-wrapper.sh",
            "--chdir",
            "/src",
            "--",
        ])
        .arg(tools.require("cargo", "Building the runtime")?)
        .args([
            "xwin",
            "build",
            "--release",
            "--offline",
            "--locked",
            "--jobs",
            "2",
            "--target",
            "x86_64-pc-windows-msvc",
            "-p",
            pkg,
        ]);
    run(tools, "Offline cross-build", cargo, log, 600)?;
    let executable = storage::checked_dir(&target, Path::new("x86_64-pc-windows-msvc/release"))
        .map_err(|error| error.to_string())?
        .join(format!("{pkg}.exe"));
    research::inspect_executable(&executable, "")?;
    let mut source_file = storage::regular_file(&executable).map_err(|error| error.to_string())?;
    let mut candidate =
        tempfile::NamedTempFile::new_in(output).map_err(|error| error.to_string())?;
    io::copy(&mut source_file, &mut candidate)
        .and_then(|_| candidate.as_file().sync_all())
        .map_err(|error| error.to_string())?;
    candidate
        .persist(output.join("runtime.exe"))
        .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn recent_log(family: Family, revision: &str, data: &Path) -> Result<String, String> {
    use std::io::{Seek, SeekFrom};
    research::checked_revision(revision)?;
    let (_, group) = research::update_group(family, data)?;
    let dir =
        storage::checked_dir(&group, Path::new(revision)).map_err(|error| error.to_string())?;
    let mut file =
        storage::regular_file(&dir.join("build.log")).map_err(|error| error.to_string())?;
    let bytes = file.metadata().map_err(|error| error.to_string())?.len();
    file.seek(SeekFrom::Start(bytes.saturating_sub(32_768)))
        .map_err(|error| error.to_string())?;
    let mut tail = vec![];
    file.take(32_768)
        .read_to_end(&mut tail)
        .map_err(|error| error.to_string())?;
    Ok(String::from_utf8_lossy(&tail).into_owned())
}
