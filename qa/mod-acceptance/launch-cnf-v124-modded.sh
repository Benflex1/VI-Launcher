#!/usr/bin/env bash
set -euo pipefail

# MODDED SESSION candidate (S3) for CNF v1.2.4-amd. Derived from the pinned
# vanilla wrapper launch-cnf-v124.sh (sha256 a592fc27...) by VI Launcher's
# mod acceptance work; under review, not verified. Differences from vanilla:
#  - Started only by VI Launcher for a modded session (VI_SESSION=modded), with
#    the installation taken from VI_INSTALLATION_ROOT ("environment" launch root).
#  - LARP_NO_MODS is not set. The verified deployment VI_MOD_DEPLOYMENT is bound
#    read-only at /app-cnf/mods (the loader's <exe-dir>\mods). The larp-root
#    folder /mods does not exist, and the prefix's AppData\Local\larp\mods is
#    masked with an empty tmpfs, so no plugin can persist outside the deployment.
#  - No vanilla state is mounted. The seven reviewed state slots (saves, cache,
#    two shader caches, Wine prefix, logs, home) are bound from the launcher-owned
#    VI_MOD_STATE_<i>_SOURCE folders; the slot set must match exactly.
#  - Modded saves are never seeded from vanilla saves.
#
# Vanilla header follows.
# Isolated, sandboxed desktop gameplay launcher for CNF v1.2.4-amd (candidate)
# Built on upstream larpcity/larp v1.2.4-linux (4674906) + 8 audited post-release
# main PRs (#2013, #2231, #1161, #2167, #1997, #1602, #1526, #2233) + minimal local delta:
#  - Upstream PR #595: keep empty D3D12MA texture blocks mapped (no RADV VA reuse faults)
#  - 8-second release-age quarantine in Store::drop_oldest() (prevents premature eviction)
#  - Upstream PR #600: v_interp_p2_f16 write_half + omod + clamp (particles/water splashes)
#  - larp-amd 19bb0d2 + 750aabb: AMD BVH atomic UAV fences + [WaveSize(32)] on 4 water shaders
#  - F8 gameplay input recorder/replayer + mem_detail telemetry + normal-priority larp-reaper
#
# Preserves frozen v1.1.7-amd + PR #595 and v1.1.8-stream untouched with completely separate caches and saves.
#
# Presets (pass as $1):
#   1440p-fg-qual  (default) 2560x1440 FSR Quality + 2x FSR FG
#   1440p-fsr-qual           2560x1440 FSR Quality + FG off
#   1440p-fg-bal             2560x1440 FSR Balanced + 2x FSR FG
#   1080p-fg                 1920x1080 FSR Quality + 2x FSR FG
#   1080p-fsr                1920x1080 FSR Quality + FG off
#   probe                    Verify sandbox isolation, checksums, controller, audio
#
# Optional env overrides:
#   CNF_KEPT_MIPS_MB=1024           (default: 1024 MiB with 8s quarantine + PR #595)
#   CNF_HOST_RAM_FLOOR_MB=768       (default: 768 MiB; 0 = off)
#   CNF_FSR_DARK_FIX=0|1            (default: 0 — set 1 for upstream PR #1206 LARP_FSR_AUTO_EXPOSURE=0 + PRE_EXPOSURE=0.25)
#   CNF_TELEMETRY=1|0               (default: 1 — writes .telemetry.csv + .telemetry.json beside session log)
#   CNF_TELEMETRY_INTERVAL_S=5      (default: 5s)
#   CNF_PRESENT_TIMING=0|1          (default: 0 — set 1 for per-frame 1%/0.1% lows in .telemetry.json)
#   CNF_WATCHDOG=1|0                (default: 1 — pass 0 for GUI-owned VI Launcher runs)

fail() { echo "Modded session refused: $*" >&2; exit 1; }
[[ "${VI_SESSION:-}" == modded ]] || fail "start it from VI Launcher as a modded session"
root="${VI_INSTALLATION_ROOT:-}"
[[ "$root" == /* && -d "$root" ]] || fail "VI_INSTALLATION_ROOT is not an installation folder"
root="$(realpath -e -- "$root")"
base="$root/cnf-eval/runtime"
pinned_victory="$root/victory-xmem-runtime-97c995c"
sdk="$root/victory-amd/fidelityfx"
mesa_inst="$root/victory-xmem-build-97c995c/deps/mesa-inst"

# The reviewed contract: deployment mount, isolated prefix and exactly these
# state slots, in this order (kind|anchor|path relative to the installation).
[[ "${VI_MOD_MOUNT:-}" == /app-cnf/mods ]] || fail "unexpected mod mount ${VI_MOD_MOUNT:-}"
[[ "${VI_MOD_WINE_PREFIX:-}" == isolated ]] || fail "the Wine prefix must be isolated"
deployment="${VI_MOD_DEPLOYMENT:-}"
[[ "$deployment" == /* && -d "$deployment" && ! -L "$deployment" ]] || fail "the mod deployment is missing"
expected_slots=(
    "saves|installation|cnf-eval/runtime/state/data-v124"
    "cache|installation|cnf-eval/runtime/state/cache-v124"
    "shader-cache|installation|cnf-eval/runtime/state/mesa-cache-v124"
    "shader-cache|installation|cnf-eval/runtime/state/vkd3d-cache-v124"
    "wine-prefix|installation|cnf-eval/runtime/state/prefix-cachyos"
    "logs|installation|cnf-eval/runtime/state/logs"
    "config|installation|cnf-eval/runtime/home"
)
[[ "${VI_MOD_STATE_COUNT:-}" == "${#expected_slots[@]}" ]] || fail "unexpected modded state slots"
slot_src=()
for i in "${!expected_slots[@]}"; do
    kind_var="VI_MOD_STATE_${i}_KIND"; anchor_var="VI_MOD_STATE_${i}_ANCHOR"
    path_var="VI_MOD_STATE_${i}_PATH"; source_var="VI_MOD_STATE_${i}_SOURCE"
    [[ "${!kind_var:-}|${!anchor_var:-}|${!path_var:-}" == "${expected_slots[$i]}" ]] \
        || fail "modded state slot $i does not match the reviewed contract"
    src="${!source_var:-}"
    [[ "$src" == /* && -d "$src" && ! -L "$src" ]] || fail "modded state folder $i is missing"
    slot_src+=("$src")
done
saves_src="${slot_src[0]}"; cache_src="${slot_src[1]}"; mesa_src="${slot_src[2]}"
vkd3d_src="${slot_src[3]}"; prefix_src="${slot_src[4]}"; logs_src="${slot_src[5]}"
home_src="${slot_src[6]}"
proton=/usr/share/steam/compatibilitytools.d/proton-cachyos-slr

larp_exe="$base/app-cnf-v124/larp-v124.exe"
larp_sha="57f74952e7c90f97dff19777ba7f798608616a9b52e315d65ded6b84932bd03e"
watchdog_bin="$base/cnf-mem-watchdog.sh"
telemetry_bin="$base/cnf-telemetry.py"

preset="${1:-1440p-fg-qual}"
mode="run"
case "$preset" in
    probe)          mode="probe"; output="2560x1440"; fsr_scale="quality";     fg="2x"  ;;
    1440p-fg-qual)  output="2560x1440"; fsr_scale="quality";     fg="2x"  ;;
    1440p-fsr-qual) output="2560x1440"; fsr_scale="quality";     fg="off" ;;
    1440p-fg-bal)   output="2560x1440"; fsr_scale="balanced";    fg="2x"  ;;
    1080p-fg)       output="1920x1080"; fsr_scale="quality";     fg="2x"  ;;
    1080p-fsr)      output="1920x1080"; fsr_scale="quality";     fg="off" ;;
    *)
        echo "Usage: $0 [1440p-fg-qual|1440p-fsr-qual|1440p-fg-bal|1080p-fg|1080p-fsr|probe] [game_dir]" >&2
        exit 2
        ;;
esac

console="${CNF_CONSOLE:-series-x}"
frame_rate="${CNF_FRAME_RATE:-240}"
display_mode="${CNF_DISPLAY_MODE:-borderless}"
fg_gen="${CNF_FG_GEN:-fsr}"
no_sparse="${CNF_NO_SPARSE:-0}"
alias_share="${CNF_ALIAS_SHARE:-1}"
memory_orphans="${CNF_MEMORY_ORPHANS:-1}"
kept_mips_mb="${CNF_KEPT_MIPS_MB:-1024}"
host_ram_floor_mb="${CNF_HOST_RAM_FLOOR_MB:-768}"
fsr_dark_fix="${CNF_FSR_DARK_FIX:-0}"
present_timing="${CNF_PRESENT_TIMING:-0}"
stream_budget="${CNF_STREAM_BUDGET:-}"
watchdog_on="${CNF_WATCHDOG:-1}"
telemetry_on="${CNF_TELEMETRY:-1}"
telemetry_interval="${CNF_TELEMETRY_INTERVAL_S:-5}"

exec 9>"${XDG_RUNTIME_DIR}/cnf-larp.lock"
flock -n 9 || { echo "A CNF session is already active" >&2; exit 1; }

test -x "$larp_exe" || { echo "Missing larp-v124.exe: $larp_exe" >&2; exit 1; }
echo "$larp_sha  $larp_exe" | sha256sum -c --status || { echo "larp-v124.exe hash mismatch" >&2; exit 1; }
test -d "$base/app-cnf-v124/shader-replace/heap-2097152" || { echo "Missing v1.2.4 wide-heap replacement shaders" >&2; exit 1; }

(
    cd "$sdk"
    sha256sum -c --status <<'CHECKSUMS'
e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb  amd_fidelityfx_loader_dx12.dll
aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace  amd_fidelityfx_upscaler_dx12.dll
e6843252f58b0341a0d80f6a20bc0d840643ee95bc48c22cac08745344577bb6  amd_fidelityfx_framegeneration_dx12.dll
CHECKSUMS
) || { echo "Pinned AMD FidelityFX SDK checksum failed" >&2; exit 1; }

# Only the generated passwd/group/machine-id live in the installation; every
# writable session folder is a launcher-owned modded state slot.
mkdir -p "$base/etc"

game="$(realpath -e -- "${2:-$root/GTA6-Build}")"
uid="$(id -u)"
gid="$(id -g)"
socket="$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
test -S "$socket"

pad_args=(--dir /dev/input --dir /run/udev/data)
shopt -s nullglob
candidates=(/dev/input/by-id/*-event-joystick /dev/input/by-path/*-event-joystick /dev/input/event*)
if [[ -n "${CNF_CONTROLLER:-}" ]]; then
    candidates=("$CNF_CONTROLLER")
fi
event=""
for candidate in "${candidates[@]}"; do
    dev=$(realpath -e -- "$candidate") || continue
    [[ "$dev" =~ ^/dev/input/event[0-9]+$ && -c "$dev" && -r "$dev" ]] || continue
    props=$(udevadm info -q property -n "$dev") || continue
    if grep -qx 'ID_INPUT_JOYSTICK=1' <<<"$props"; then
        event=$dev
        break
    fi
done
if [[ -n "$event" ]]; then
    for dev in "$event" /sys/class/input/"${event##*/}"/device/js*; do
        dev="/dev/input/${dev##*/}"
        [[ -c "$dev" && -r "$dev" ]] || continue
        pad_args+=(--dev-bind "$dev" "$dev")
        metadata="/run/udev/data/c$(stat -c "%Hr:%Lr" "$dev")"
        [[ -f "$metadata" ]] && pad_args+=(--ro-bind "$metadata" "$metadata")
    done
    echo "Controller: $event"
elif [[ -n "${CNF_CONTROLLER:-}" ]]; then
    echo "Controller is not a readable joystick: $CNF_CONTROLLER" >&2
    exit 1
else
    echo "No readable joystick detected. Starting with keyboard/mouse support." >&2
fi

pulse="$XDG_RUNTIME_DIR/pulse/native"
test -S "$pulse" || { echo "Audio socket missing"; exit 1; }
test -f "$game/shaders.rpf"
test -f "$game/game_scarlett_master.exe"
test -x "$proton/files/bin/wine"

printf 'root:x:0:0:root:/root:/bin/bash\ncnf:x:%s:%s:CNF:/home/cnf:/bin/bash\n' "$uid" "$gid" > "$base/etc/passwd"
printf 'root:x:0:\ncnf:x:%s:\n' "$gid" > "$base/etc/group"
[ -f "$base/etc/machine-id" ] || systemd-id128 new > "$base/etc/machine-id"

session_ts="$(date +%Y%m%d-%H%M%S)"
session_log_rel="logs/play-cnf-v124-modded-${preset}-${session_ts}.log"
session_log_host="$logs_src/${session_log_rel#logs/}"

echo "Launching CNF v1.2.4-amd MODDED (deployment $deployment): preset=$preset output=$output fsr=$fsr_scale fg=$fg($fg_gen) kept_mips=${kept_mips_mb}MB ram_floor=${host_ram_floor_mb}MB darkfix=$fsr_dark_fix watchdog=$watchdog_on telemetry=$telemetry_on"

run_bwrap() {
    local use_exec="${1:-0}"
    local cmd=(
        systemd-run --user --scope --collect -q
        -p MemoryHigh=21G
        -p MemoryMax=22G
        -p MemorySwapMax=0
        bwrap
        --unshare-all
        --die-with-parent
        --new-session
        --cap-drop ALL
        --clearenv
        --hostname cnf-v124-modded
        --ro-bind /usr /usr
        --symlink usr/bin /bin
        --symlink usr/bin /sbin
        --symlink usr/lib /lib
        --symlink usr/lib /lib64
        --proc /proc
        --ro-bind /sys /sys
        --dev /dev
        --dev-bind /dev/ntsync /dev/ntsync
        --dir /dev/dri
        --dev-bind /dev/dri/renderD128 /dev/dri/renderD128
        --tmpfs /dev/shm
        --tmpfs /tmp
        --tmpfs /run
        "${pad_args[@]}"
        --dir /var
        --dir /var/tmp
        --perms 0700 --dir "/run/user/$uid"
        --ro-bind "$socket" "/run/user/$uid/wayland-0"
        --dir "/run/user/$uid/pulse"
        --ro-bind "$pulse" "/run/user/$uid/pulse/native"
        --setenv PULSE_SERVER "unix:/run/user/$uid/pulse/native"
        --ro-bind "$base/etc/passwd" /etc/passwd
        --ro-bind "$base/etc/group" /etc/group
        --ro-bind "$base/etc/machine-id" /etc/machine-id
        --ro-bind /etc/os-release /etc/os-release
        --ro-bind-try /etc/nsswitch.conf /etc/nsswitch.conf
        --ro-bind-try /etc/ld.so.cache /etc/ld.so.cache
        --ro-bind-try /etc/fonts /etc/fonts
        --bind "$home_src" /home/cnf
        --tmpfs /home/cnf/state
        --bind "$saves_src" /home/cnf/state/data-v124
        --bind "$cache_src" /home/cnf/state/cache-v124
        --bind "$mesa_src" /home/cnf/state/mesa-cache-v124
        --bind "$vkd3d_src" /home/cnf/state/vkd3d-cache-v124
        --bind "$prefix_src" /home/cnf/state/prefix-cachyos
        --tmpfs /home/cnf/state/prefix-cachyos/drive_c/users/steamuser/AppData/Local/larp/mods
        --bind "$logs_src" /home/cnf/state/logs
        --dir /app-cnf
        --ro-bind "$larp_exe" /app-cnf/larp.exe
        --ro-bind "$deployment" /app-cnf/mods
        --ro-bind "$base/app-cnf-v124/shader-replace" /app-cnf/shader-replace
        --ro-bind "$pinned_victory/app/d3d12.dll" /app-cnf/d3d12.dll
        --ro-bind "$pinned_victory/app/d3d12core.dll" /app-cnf/d3d12core.dll
        --ro-bind "$pinned_victory/app/dxgi.dll" /app-cnf/dxgi.dll
        --ro-bind "$pinned_victory/app/d3dcompiler_47.dll" /app-cnf/d3dcompiler_47.dll
        --ro-bind "$pinned_victory/app/dxc" /app-dxc
        --dir /sdk
        --ro-bind "$sdk/amd_fidelityfx_loader_dx12.dll" /sdk/amd_fidelityfx_loader_dx12.dll
        --ro-bind "$sdk/amd_fidelityfx_upscaler_dx12.dll" /sdk/amd_fidelityfx_upscaler_dx12.dll
        --ro-bind "$sdk/amd_fidelityfx_framegeneration_dx12.dll" /sdk/amd_fidelityfx_framegeneration_dx12.dll
        --ro-bind "$proton" /home/cnf/proton
        --ro-bind "$game" /game
        --ro-bind "$mesa_inst" /work/deps/mesa-inst
        --setenv HOME /home/cnf
        --setenv USER cnf
        --setenv LOGNAME cnf
        --setenv PATH /usr/bin
        --setenv LANG C.UTF-8
        --setenv TERM xterm-256color
        --setenv XDG_RUNTIME_DIR "/run/user/$uid"
        --setenv WAYLAND_DISPLAY wayland-0
        --setenv WINEPREFIX /home/cnf/state/prefix-cachyos
        --setenv VK_DRIVER_FILES /work/deps/mesa-inst/share/vulkan/icd.d/radeon_icd.x86_64.json
        --setenv CNF_CONSOLE "$console"
        --setenv CNF_OUTPUT "$output"
        --setenv CNF_FSR_SCALE "$fsr_scale"
        --setenv CNF_FG "$fg"
        --setenv CNF_FG_GEN "$fg_gen"
        --setenv CNF_FRAME_RATE "$frame_rate"
        --setenv CNF_DISPLAY_MODE "$display_mode"
        --setenv CNF_NO_SPARSE "$no_sparse"
        --setenv CNF_ALIAS_SHARE "$alias_share"
        --setenv CNF_MEMORY_ORPHANS "$memory_orphans"
        --setenv CNF_KEPT_MIPS_MB "$kept_mips_mb"
        --setenv CNF_HOST_RAM_FLOOR_MB "$host_ram_floor_mb"
        --setenv CNF_FSR_DARK_FIX "$fsr_dark_fix"
        --setenv CNF_PRESENT_TIMING "$present_timing"
        --setenv CNF_STREAM_BUDGET "$stream_budget"
        --setenv CNF_LOG_REL "$session_log_rel"
        --chdir /home/cnf/state
        /usr/bin/bash -s -- "$mode"
    )
    if [[ "$use_exec" == "1" ]]; then
        exec "${cmd[@]}" <<'INNER'
set -euo pipefail
state=/home/cnf/state
proton=/home/cnf/proton
export WINESERVER="$proton/files/bin/wineserver"
export WINEFSYNC=1
export WINEDEBUG=-all
export GLIBC_TUNABLES=glibc.pthread.rseq=0
wine() { LD_LIBRARY_PATH="$proton/files/lib/x86_64-linux-gnu" "$proton/files/bin/wine" "$@"; }
if [[ "$1" != probe ]]; then trap 'timeout 5s "$WINESERVER" -k >/dev/null 2>&1 || true' EXIT; fi
mkdir -p "$state"/{cache-v124,data-v124,logs,mesa-cache-v124,vkd3d-cache-v124}
export MESA_SHADER_CACHE_DIR="$state/mesa-cache-v124"
export MESA_SHADER_CACHE_MAX_SIZE=10G
export VKD3D_SHADER_CACHE_PATH="$state/vkd3d-cache-v124"
export RADV_PERFTEST=nosam
export DISABLE_LSFGVK=1
export DISABLE_MANGOHUD=1
export LARP_NO_ADVISOR=1
export LARP_LANGUAGE=en
export LARP_GAME_DIR='Z:\game'
export LARP_CACHE_DIR='Z:\home\cnf\state\cache-v124'
export LARP_DATA_DIR='Z:\home\cnf\state\data-v124'
export LARP_DXIL='Z:\app-dxc\dxil.dll'
export LARP_SHADER_REPLACE='Z:\app-cnf\shader-replace'
export LARP_VIEW_HEAP=uncapped
export LARP_FSR_PATH='Z:\sdk'
export LARP_WINE_NO_SPARSE="$CNF_NO_SPARSE"
export LARP_ALIAS_SHARE="$CNF_ALIAS_SHARE"
export LARP_MEMORY_ORPHANS="$CNF_MEMORY_ORPHANS"
export LARP_KEPT_MIPS_MB="$CNF_KEPT_MIPS_MB"
export LARP_HOST_RAM_FLOOR_MB="$CNF_HOST_RAM_FLOOR_MB"
if [[ "$CNF_FSR_DARK_FIX" == "1" ]]; then export LARP_FSR_AUTO_EXPOSURE=0; export LARP_FSR_PRE_EXPOSURE=0.25; fi
if [[ "$CNF_PRESENT_TIMING" == "1" ]]; then export LARP_PRESENT_TIMING=1; fi
export LARP_RESOLUTION="$CNF_OUTPUT"
export LARP_DISPLAY_MODE="$CNF_DISPLAY_MODE"
export LARP_FRAME_RATE="$CNF_FRAME_RATE"
export LARP_UPSCALER='fsr'
export LARP_UPSCALER_SCALE="$CNF_FSR_SCALE"
export LARP_FRAME_GENERATION="$CNF_FG"
export LARP_FRAME_GENERATOR="$CNF_FG_GEN"
export WINEDLLOVERRIDES='mmdevapi=b;d3d12,d3d12core,dxgi=n;d3dcompiler_47=n,b;winemenubuilder.exe=d'
if [[ "$1" == probe ]]; then
    echo "=== CNF v1.2.4-amd MODDED Sandbox Probe ==="
    echo "Mods mount: $(ls -A /app-cnf/mods 2>/dev/null | wc -l) entries, writable: $(touch /app-cnf/mods/.probe 2>/dev/null && echo YES || echo NO)"
    echo "Prefix larp\\mods entries: $(ls -A /home/cnf/state/prefix-cachyos/drive_c/users/steamuser/AppData/Local/larp/mods 2>/dev/null | wc -l)"
    echo "LARP_NO_MODS: ${LARP_NO_MODS:-unset}"
    echo "Hostname: $(hostname)"
    echo "Network interfaces: $(ip -o link show 2>/dev/null | awk -F': ' '{print $2}' | tr '\n' ' ' || ls /sys/class/net)"
    echo "Game mount writable: $(touch /game/.probe 2>/dev/null && echo YES || echo NO)"
    echo "Data dir: $LARP_DATA_DIR"
    echo "Cache dir: $LARP_CACHE_DIR"
    echo "Other state entries (expect the six slots only): $(ls -A /home/cnf/state | tr '\n' ' ')"
    echo "Shader replacements (portable): $(ls /app-cnf/shader-replace/*.dxil 2>/dev/null | wc -l)"
    echo "Shader replacements (heap-2097152): $(ls /app-cnf/shader-replace/heap-2097152/*.dxil 2>/dev/null | wc -l)"
    echo "Memory flags: LARP_KEPT_MIPS_MB=$LARP_KEPT_MIPS_MB LARP_HOST_RAM_FLOOR_MB=$LARP_HOST_RAM_FLOOR_MB LARP_MEMORY_ORPHANS=$LARP_MEMORY_ORPHANS"
    echo "Probe OK"
    exit 0
fi
log="$state/$CNF_LOG_REL"
extra_args=()
if [[ -n "$CNF_STREAM_BUDGET" ]]; then extra_args+=(--stream-budget "$CNF_STREAM_BUDGET"); fi
wine /app-cnf/larp.exe run 'Z:\game\game_scarlett_master.exe' --execute --console "$CNF_CONSOLE" "${extra_args[@]}" 2>&1 | tee "$log"
INNER
    else
        "${cmd[@]}" <<'INNER'
set -euo pipefail
state=/home/cnf/state
proton=/home/cnf/proton
export WINESERVER="$proton/files/bin/wineserver"
export WINEFSYNC=1
export WINEDEBUG=-all
export GLIBC_TUNABLES=glibc.pthread.rseq=0
wine() { LD_LIBRARY_PATH="$proton/files/lib/x86_64-linux-gnu" "$proton/files/bin/wine" "$@"; }
if [[ "$1" != probe ]]; then trap 'timeout 5s "$WINESERVER" -k >/dev/null 2>&1 || true' EXIT; fi
mkdir -p "$state"/{cache-v124,data-v124,logs,mesa-cache-v124,vkd3d-cache-v124}
export MESA_SHADER_CACHE_DIR="$state/mesa-cache-v124"
export MESA_SHADER_CACHE_MAX_SIZE=10G
export VKD3D_SHADER_CACHE_PATH="$state/vkd3d-cache-v124"
export RADV_PERFTEST=nosam
export DISABLE_LSFGVK=1
export DISABLE_MANGOHUD=1
export LARP_NO_ADVISOR=1
export LARP_LANGUAGE=en
export LARP_GAME_DIR='Z:\game'
export LARP_CACHE_DIR='Z:\home\cnf\state\cache-v124'
export LARP_DATA_DIR='Z:\home\cnf\state\data-v124'
export LARP_DXIL='Z:\app-dxc\dxil.dll'
export LARP_SHADER_REPLACE='Z:\app-cnf\shader-replace'
export LARP_VIEW_HEAP=uncapped
export LARP_FSR_PATH='Z:\sdk'
export LARP_WINE_NO_SPARSE="$CNF_NO_SPARSE"
export LARP_ALIAS_SHARE="$CNF_ALIAS_SHARE"
export LARP_MEMORY_ORPHANS="$CNF_MEMORY_ORPHANS"
export LARP_KEPT_MIPS_MB="$CNF_KEPT_MIPS_MB"
export LARP_HOST_RAM_FLOOR_MB="$CNF_HOST_RAM_FLOOR_MB"
if [[ "$CNF_FSR_DARK_FIX" == "1" ]]; then export LARP_FSR_AUTO_EXPOSURE=0; export LARP_FSR_PRE_EXPOSURE=0.25; fi
if [[ "$CNF_PRESENT_TIMING" == "1" ]]; then export LARP_PRESENT_TIMING=1; fi
export LARP_RESOLUTION="$CNF_OUTPUT"
export LARP_DISPLAY_MODE="$CNF_DISPLAY_MODE"
export LARP_FRAME_RATE="$CNF_FRAME_RATE"
export LARP_UPSCALER='fsr'
export LARP_UPSCALER_SCALE="$CNF_FSR_SCALE"
export LARP_FRAME_GENERATION="$CNF_FG"
export LARP_FRAME_GENERATOR="$CNF_FG_GEN"
export WINEDLLOVERRIDES='mmdevapi=b;d3d12,d3d12core,dxgi=n;d3dcompiler_47=n,b;winemenubuilder.exe=d'
log="$state/$CNF_LOG_REL"
extra_args=()
if [[ -n "$CNF_STREAM_BUDGET" ]]; then extra_args+=(--stream-budget "$CNF_STREAM_BUDGET"); fi
wine /app-cnf/larp.exe run 'Z:\game\game_scarlett_master.exe' --execute --console "$CNF_CONSOLE" "${extra_args[@]}" 2>&1 | tee "$log"
INNER
    fi
}

# Foreground exec for probe or GUI-owned runs (CNF_WATCHDOG=0 + CNF_TELEMETRY=0)
# so VI Launcher retains direct child PID / systemd-run scope ownership.
if [[ "$mode" == "probe" || ( "$watchdog_on" != "1" && "$telemetry_on" != "1" ) ]]; then
    run_bwrap 1
    exit $?
fi

wd_log="$logs_src/watchdog-modded-${session_ts}.log"
run_bwrap 0 &
game_pid=$!
wd_pid=""
tel_pid=""
cleanup_helpers() {
    if [[ -n "$wd_pid" ]] && kill -0 "$wd_pid" 2>/dev/null; then
        kill "$wd_pid" 2>/dev/null || true
    fi
    if [[ -n "$tel_pid" ]] && kill -0 "$tel_pid" 2>/dev/null; then
        kill -TERM "$tel_pid" 2>/dev/null || true
        wait "$tel_pid" 2>/dev/null || true
    fi
}
trap cleanup_helpers EXIT INT TERM

if [[ "$watchdog_on" == "1" && -x "$watchdog_bin" ]]; then
    "$watchdog_bin" --pid "$game_pid" --log "$wd_log" &
    wd_pid=$!
fi
if [[ "$telemetry_on" == "1" && -x "$telemetry_bin" ]]; then
    python3 "$telemetry_bin" --pid "$game_pid" --log "$session_log_host" --out-prefix "${session_log_host%.log}" --interval "$telemetry_interval" &
    tel_pid=$!
fi

wait "$game_pid"
rc=$?
cleanup_helpers
exit "$rc"
