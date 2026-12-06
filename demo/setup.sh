#!/usr/bin/env bash
# Create a throwaway demo repository for recording the README GIF.
# Usage: demo/setup.sh [DIR]   (default: /tmp/billing-service)
set -euo pipefail

DIR="${1:-/tmp/billing-service}"
rm -rf "$DIR"
mkdir -p "$DIR/tests"
cd "$DIR"

git init -q -b main
git config user.name "demo"
git config user.email "demo@example.com"

cat > README.md <<'EOF'
# billing-service

Invoice export for the billing API.
EOF

cat > pyproject.toml <<'EOF'
[project]
name = "billing-service"
version = "0.1.0"
EOF

cat > tests/test_export.sh <<'EOF'
#!/usr/bin/env bash
echo "test_csv_header ... ok"
echo "test_csv_totals ... FAILED"
echo "  expected 1042.50, got 1042.49 (rounding)"
exit 1
EOF
chmod +x tests/test_export.sh

git add .
git commit -q -m "billing-service skeleton"
echo "$DIR"
