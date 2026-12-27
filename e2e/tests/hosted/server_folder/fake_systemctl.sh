#!/bin/sh
shift
command=$1
for name; do :; done
unit="$HOME/.config/systemd/user/$name"
process="$HOME/$name.pid"

stop() {
  [ -f "$process" ] || return 0
  kill "$(cat "$process")" 2>/dev/null
  while kill -0 "$(cat "$process")" 2>/dev/null; do sleep 0.05; done
  rm -f "$process"
}

case $command in
  stop) stop ;;
  show) kill -0 "$(cat "$process")" 2>/dev/null && echo 0 || echo 3 ;;
  restart)
    stop
    variables=$(sed -n 's/^EnvironmentFile=//p' "$unit")
    set -a
    [ -n "$variables" ] && . "$variables"
    set +a
    eval "exec $(sed -n 's/^ExecStart=//p' "$unit")" >>"$HOME/$name.log" 2>&1 </dev/null &
    echo $! >"$process"
    ;;
esac
