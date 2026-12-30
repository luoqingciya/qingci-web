#!/bin/sh
# SPA 导航沿用首次加载的文档策略。仅主站的 SPA 和公开页面入口可以请求相机。
set -eu
domain=${SITE_DOMAIN:-localhost}
host=$(printf '%s' "${domain%%:*}" | tr '[:upper:]' '[:lower:]')
{
    printf 'map "$host$uri" $qc_camera {\n    default "";\n'
    # 仅接受显式域名，不能让通配证书、其它站点或配置中的特殊字符扩大权限。
    case "$host" in
        ''|*[!a-z0-9.-]*|.*|*.|*..*|admin.*|blog.*|share.*|exam.*) ;;
        *)
            case "$host" in
                www.*|localhost|[0-9]*.[0-9]*.[0-9]*.[0-9]*) prefix='' ;;
                *) prefix='(?:www\.)?' ;;
            esac
            printf '    ~^%s\\Q%s\\E/(?:index\\.html|social-card/_/page)\\z self;\n' "$prefix" "$host"
            ;;
    esac
    printf '}\n'
} > "${1:-/etc/nginx/conf.d/camera-policy.conf}"
