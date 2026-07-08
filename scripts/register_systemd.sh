#!/usr/bin/env bash
# Register oganai-daemon as a systemd user service (Linux)
set -euo pipefail
SERVICE_FILE="$HOME/.config/systemd/user/oganai.service"
mkdir -p "$(dirname "$SERVICE_FILE")"
cat > "$SERVICE_FILE" <<'EOF'
[Unit]
Description=Oganai background daemon (user)

[Service]
ExecStart=%h/.local/bin/oganai-daemon
Restart=on-failure

[Install]
WantedBy=default.target
EOF

systemctl --user daemon-reload
systemctl --user enable --now oganai.service
echo "Oganai systemd user service installed and started."
