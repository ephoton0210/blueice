#!/bin/sh
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

set -eu

output=$1
built_at=$(/bin/date -u '+%Y-%m-%dT%H:%M:%SZ')
revision=$(GIT_OPTIONAL_LOCKS=0 /usr/bin/git -C "$SRCROOT" rev-parse --short=10 HEAD 2>/dev/null || true)
if [ -n "$revision" ]; then
    changes=$(GIT_OPTIONAL_LOCKS=0 /usr/bin/git -C "$SRCROOT" status --porcelain 2>/dev/null || true)
    if [ -n "$changes" ]; then
        revision="${revision}+local"
    fi
fi

/bin/mkdir -p "$(/usr/bin/dirname "$output")"
cat > "$output" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>builtAt</key><string>$built_at</string>
    <key>revision</key><string>$revision</string>
</dict>
</plist>
EOF
