#!/usr/bin/env bash
# Measures idle memory only (the number the website publishes): release build, fresh profile, no debug log, settled.
#
#   scripts/idle-memory.sh                    build, then 3 fresh starts held 5 minutes each (about 17 minutes)
#   scripts/idle-memory.sh --no-build         reuse the release build
#   scripts/idle-memory.sh --runs 5 --hold 600
#   scripts/idle-memory.sh --breakdown        also name what holds the private working set in the last run
#   scripts/idle-memory.sh --linger 120       keep the last run alive, sampling every 5 s, to compare with Task Manager
#   scripts/idle-memory.sh --reopen 5         after the last run, open and close 5 times 15 s apart: CPU per cycle, memory
#
# Prints the curve during each hold, each run and the median and minimum of Task Manager's "Memory" (private working
# set), the working set and private bytes; the output is also saved to run/idle-memory.txt. Parks the pointer once per
# run (and moves it to open the notch with --reopen) and gates nothing. The test starts its own notch, which asks a running notch to close; restart yours with
# scripts/reload.sh.
set -euo pipefail
cd "$(dirname "$0")/.."

build=1
extra_arguments=()
while [ $# -gt 0 ]; do
    case "$1" in
        --no-build) build=0 ;;
        --breakdown) extra_arguments+=(--breakdown) ;;
        --runs | --hold | --linger | --reopen) extra_arguments+=("$1" "$2"); shift ;;
        -h | --help) sed -n '2,14p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done

[ "$build" = 1 ] && cargo +stable-x86_64-pc-windows-msvc build --release

mkdir -p run
cp target/x86_64-pc-windows-msvc/release/foldline.exe run/foldline-idle.exe

cargo +stable-x86_64-pc-windows-msvc run --release --quiet -p notch --example idle_memory -- \
    --exe "$(cygpath -w "$PWD/run/foldline-idle.exe")" \
    --profile "$(cygpath -w "$PWD/run/idle-profile")" \
    "${extra_arguments[@]}" | tee run/idle-memory.txt
