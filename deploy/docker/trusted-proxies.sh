#!/bin/sh
set -eu
# Populated only from the container operator's configuration, never request headers.
dest=/etc/nginx/snippets/trusted-proxies.conf
: > "$dest"
set -f
for net in $(printf '%s' "${TRUSTED_PROXY_CIDRS:-}" | tr ',' ' '); do
    if ! printf '%s\n' "$net" | grep -Eq '^([0-9.]+|[a-fA-F0-9:]*:[a-fA-F0-9:.]+)(/[1-9][0-9]{0,2})?$'; then
        echo 'Invalid TRUSTED_PROXY_CIDRS. Supply individual proxy IPs or CIDRs.' >&2
        exit 1
    fi
    printf 'set_real_ip_from %s;\n' "$net" >> "$dest"
done
