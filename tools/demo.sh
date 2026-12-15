#!/bin/sh
# Run on the QNX target as root, after karated and karate-ctl are built
# for x86_64-pc-nto-qnx800. See docs/build.md.
#
#   KARATE_BIN=/tmp sh demo.sh vitals
#   KARATE_BIN=/tmp sh demo.sh infusion
#   KARATE_BIN=/tmp sh demo.sh pacemaker
#   KARATE_BIN=/tmp sh demo.sh ventilator
#   KARATE_BIN=/tmp sh demo.sh surgical
set -eu

PROFILE=${1:-vitals}
BIN=${KARATE_BIN:-.}

if [ ! -x "$BIN/karated" ] || [ ! -x "$BIN/karate-ctl" ]; then
    echo "need karated and karate-ctl in $BIN (or set KARATE_BIN)" >&2
    exit 1
fi

"$BIN/karated" --profile "$PROFILE" >/tmp/karate-rt.log 2>&1 &
pid=$!
sleep 1

if [ ! -e /dev/karate ]; then
    echo "no /dev/karate; karated log:" >&2
    cat /tmp/karate-rt.log >&2 || true
    kill "$pid" 2>/dev/null || true
    exit 1
fi

echo "== read =="
cat /dev/karate

echo "== status under priority-10 load =="
"$BIN/karate-ctl" load 3 &
load=$!
i=0
while [ "$i" -lt 3 ]; do
    line=$(cat /dev/karate)
    echo "$line"
    i=$((i + 1))
    sleep 1
done
wait "$load" || true

case "$line" in
    *misses=0\ *) ;;
    *)
        echo "expected misses=0 before the stall" >&2
        echo "---- karated log ----" >&2
        cat /tmp/karate-rt.log >&2 || true
        kill "$pid" 2>/dev/null || true
        exit 1
        ;;
esac

echo "== stall =="
"$BIN/karate-ctl" fault stall
sleep 1
line=$(cat /dev/karate)
echo "$line"
"$BIN/karate-ctl" status
case "$line" in
    *state=Failsafe*misses=1\ *) ;;
    *)
        echo "expected state=Failsafe and misses=1" >&2
        cat /tmp/karate-rt.log >&2 || true
        kill "$pid" 2>/dev/null || true
        exit 1
        ;;
esac

echo "== reset =="
"$BIN/karate-ctl" reset
sleep 1
line=$(cat /dev/karate)
echo "$line"
case "$line" in
    *state=Normal*) ;;
    *)
        echo "expected state=Normal after reset" >&2
        kill "$pid" 2>/dev/null || true
        exit 1
        ;;
esac

if [ "$PROFILE" = "pacemaker" ]; then
    echo "== insight =="
    "$BIN/karate-ctl" insight || true

    echo "== arrhythmia =="
    "$BIN/karate-ctl" fault arrhythmia
    sleep 2
    line=$(cat /dev/karate)
    echo "$line"
    "$BIN/karate-ctl" insight || true
    case "$line" in
        *state=Failsafe*mode=VVI*) ;;
        *)
            echo "expected Failsafe VVI after arrhythmia" >&2
            cat /tmp/karate-rt.log >&2 || true
            kill "$pid" 2>/dev/null || true
            exit 1
            ;;
    esac

    echo "== reset after arrhythmia =="
    "$BIN/karate-ctl" reset
    sleep 1
    line=$(cat /dev/karate)
    echo "$line"
    case "$line" in
        *state=Normal*mode=AAI*) ;;
        *)
            echo "expected Normal AAI after reset" >&2
            kill "$pid" 2>/dev/null || true
            exit 1
            ;;
    esac
fi

if [ "$PROFILE" = "ventilator" ]; then
    echo "== overpressure =="
    "$BIN/karate-ctl" fault overpressure
    sleep 1
    line=$(cat /dev/karate)
    echo "$line"
    case "$line" in
        *state=Failsafe*blower=0*exp=1*) ;;
        *)
            echo "expected Failsafe with the blower off and the expiratory path open" >&2
            kill "$pid" 2>/dev/null || true
            exit 1
            ;;
    esac
    "$BIN/karate-ctl" reset
    sleep 1
fi

if [ "$PROFILE" = "surgical" ]; then
    echo "== force limit =="
    "$BIN/karate-ctl" fault force
    sleep 1
    line=$(cat /dev/karate)
    echo "$line"
    case "$line" in
        *state=Failsafe*stop=1*) ;;
        *)
            echo "expected Failsafe with stop=1" >&2
            kill "$pid" 2>/dev/null || true
            exit 1
            ;;
    esac
    "$BIN/karate-ctl" reset
    sleep 1
fi

echo "== alert log =="
grep "karate alert" /tmp/karate-rt.log || true

kill "$pid" 2>/dev/null || true
wait "$pid" 2>/dev/null || true
echo "demo finished"
