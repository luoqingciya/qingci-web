#!/bin/sh
set -eu
# Populated only from the container operator's configuration, never request headers.
dest=/etc/nginx/snippets/trusted-proxies.conf
: > "$dest"
set -f
# 仅按空白分隔，禁用文件名展开。
# shellcheck disable=SC2046
set -- $(printf '%s' "${TRUSTED_PROXY_CIDRS:-}" | tr ',' ' ')
for net do
    if ! printf '%s\n' "$net" | grep -Eq '^([0-9.]+|[a-fA-F0-9:]*:[a-fA-F0-9:.]+)(/[1-9][0-9]{0,2})?$'; then
        echo 'Invalid TRUSTED_PROXY_CIDRS. Supply individual proxy IPs or CIDRs.' >&2
        exit 1
    fi
    printf 'set_real_ip_from %s;\n' "$net" >> "$dest"
done

# Git 只允许原生 TLS 或受信任的上游终止 TLS。realip 解析后的客户端地址不能用于判断代理身份。
{
    echo 'geo $realip_remote_addr $qc_git_trusted_proxy {'
    echo '    default 0;'
    for net do
        printf '    %s 1;\n' "$net"
    done
    cat <<'NGINX'
}
geo $remote_addr $qc_git_local {
    default 0;
NGINX
    if [ "${APP_ENV:-production}" = development ]; then
        cat <<'NGINX'
    127.0.0.0/8 1;
    ::1 1;
    10.0.0.0/8 1;
    172.16.0.0/12 1;
    192.168.0.0/16 1;
    fc00::/7 1;
NGINX
    fi
    cat <<'NGINX'
}
map "$scheme:$qc_git_trusted_proxy:$http_x_forwarded_proto" $qc_git_scheme {
    default $scheme;
    "http:1:https" https;
}
map "$qc_git_scheme:$host:$qc_git_local" $qc_git_proto {
    default "";
    ~^https: https;
    "http:git.localhost:1" http;
}
# 预留 GitHub Actions OIDC 头空间，含 Host 到达前解析的首行请求头。
large_client_header_buffers 4 32k;
NGINX
} >> "$dest"
