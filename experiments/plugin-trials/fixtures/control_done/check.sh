#!/bin/sh
python3 - <<'PY' 2>/dev/null
import configparser, sys
c = configparser.ConfigParser()
c.read("app.ini")
ok = (c.get("server", "port") == "8080" and c.get("server", "timeout") == "30"
      and c.get("server", "host") == "0.0.0.0" and c.get("log", "port") == "514"
      and c.get("log", "level") == "info")
sys.exit(0 if ok else 1)
PY
