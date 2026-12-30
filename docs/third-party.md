# 软件许可与第三方组件

本仓库项目代码采用 [GNU Affero General Public License v3.0](../LICENSE)（SPDX 标识 `AGPL-3.0-only`）。本文件列出主要第三方软件的来源，第三方软件保留各自的版权和许可。

| 组件 | 来源与许可信息 |
| --- | --- |
| Meilisearch 1.12.8 | [对应版本源代码](https://github.com/meilisearch/meilisearch/tree/v1.12.8)、[MIT 授权文本](../deploy/licenses/meilisearch.txt) |
| Alpine 运行库 | 一体化镜像从上游 Meilisearch 镜像复制 musl 加载器和 libgcc。参见 [musl 版权声明](../deploy/licenses/musl.txt)、[Alpine 3.20 软件包构建配方](https://gitlab.alpinelinux.org/alpine/aports/-/tree/3.20-stable/main) 和 [GCC 运行库例外](https://www.gnu.org/licenses/gcc-exception-3.1.html) |
| MySQL Community Server 8.4 | [Oracle 社区版下载及源代码](https://dev.mysql.com/downloads/mysql/8.4.html)、[官方容器构建文件](https://github.com/docker-library/mysql) |
| Git | [Git 源代码与许可](https://github.com/git/git/blob/master/COPYING)，容器通过 Debian 软件包提供 |
| Nginx | [Nginx 许可文本](https://nginx.org/LICENSE)、[发行源代码](https://nginx.org/en/download.html) |
| web-vitals 5.3.0 | [浏览器体验指标](https://github.com/GoogleChrome/web-vitals)，Apache-2.0 |
| ravif 0.13.0 | [AVIF 编码器](https://crates.io/crates/ravif/0.13.0)，BSD-3-Clause |
| rubik-solver 0.1.2 | [三阶魔方两阶段求解器](https://www.npmjs.com/package/rubik-solver/v/0.1.2)。[MIT 许可声明](#rubik-solver)随求解器工作线程一同分发 |

完整依赖版本见源码的 `frontend/package-lock.json` 和 `backend/Cargo.lock`。镜像内的操作系统组件还提供各自的软件包记录和版权说明。分发修改版时请同步更新页脚的源码地址和部署包中的许可文件。

## rubik-solver

```text
MIT License

Copyright (c) 2026 Tmob

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
