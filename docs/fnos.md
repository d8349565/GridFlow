# 汇格 · GridFlow 飞牛版

在飞牛桌面打开汇格，上传 Excel 或 CSV 即可汇总和拆分。批量重命名支持 Excel，处理的是上传副本，完成后可以下载 ZIP。原有的汇总配置、重命名加密配置、历史和导出功能在浏览器内使用。

## 安装

1. 飞牛系统需要支持统一网关，国内版从 fnOS `1.1.3100` 起提供该能力。Intel 和 AMD 设备选 `x86_64.fpk`，ARM 64 位设备选 `arm64.fpk`。
2. 打开飞牛 **应用中心 → 手动安装**，选择对应的 FPK。启用后点 **打开**，也可从飞牛桌面进入汇格。
3. 本地构建默认生成未签名调试包，安装界面可能提示第三方应用未经验证。如果设备要求签名，需要用飞牛开发者证书重新打包。

已装飞牛版 2.3.0 时，可在原存储空间手动安装同架构的 2.3.1 进行升级。

上传文件、草稿和结果存放在 NAS 的应用数据目录。每个飞牛账号使用自己的工作台。应用由飞牛统一网关提供入口，安装后无需填写端口或配置 Docker。

一次最多上传 500 MB，单个文件仍受对应功能的大小限制。NAS 共享目录可通过电脑映射盘选取文件，导出由浏览器处理。

## 构建

在相应架构的 Linux 构建机上准备 Node.js、Rust、编译链接工具、`curl`、`unzip` 和飞牛 `fnpack` 1.3.3，然后运行对应命令。

```bash
npm ci
npm run package:fnos -- x86
# 在 64 位 ARM 构建机使用 npm run package:fnos -- arm
```

安装包生成在 `release/fnos/`，版本号由 `fnos/package/manifest` 决定。脚本自动获取并校验该架构的 DuckDB 1.5.6，也可通过 `DUCKDB_LIB_DIR` 使用已有的 Linux 库。准备好的开发者证书可通过 `--signed` 选项用于打包。

如果已经交叉编译出 Linux `gridflow-fnos`，可用 `GRIDFLOW_FNOS_SERVER` 指定二进制，用 `--stage` 生成待打包目录。将该目录移到 Linux 后，确认 `cmd/main` 和 `app/server/gridflow-fnos` 有执行权限，再用 `fnpack build --nosign --directory <目录>` 生成调试包。
