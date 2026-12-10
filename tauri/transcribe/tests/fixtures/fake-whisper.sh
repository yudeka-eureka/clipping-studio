#!/bin/sh
echo "$@" >> "$FAKE_LOG"
case " $* " in *" -dl "*) echo "whisper_full_with_state: auto-detected language: ms (p = 0.612)" >&2; exit 0;; esac
n=${FAKE_SEGMENTS:-6}
sleep ${FAKE_START_DELAY:-0}
i=0
while [ $i -lt $n ]; do
  printf '[00:00:%02d.000 --> 00:00:%02d.500]   segment %d\n' $i $i $i
  echo "whisper_print_progress_callback: progress = $(( (i + 1) * 100 / n ))%" >&2
  i=$((i + 1))
  sleep ${FAKE_DELAY:-0.3}
done
