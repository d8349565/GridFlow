# 汇格 · GridFlow

汇格支持在 Windows 和飞牛 NAS 上汇总、拆分 Excel / CSV 表格，也能按表内内容批量重命名 Excel 文件。

## 下载与使用 (Installation)

| 平台 | 下载 | 安装 |
| --- | --- | --- |
| Windows 10 / 11（x64） | [Windows 便携版](https://github.com/d8349565/GridFlow/releases/latest) | 解压完整 ZIP，运行 `GridFlow.exe`。需要 WebView2 运行时。 |
| 飞牛 fnOS（x86_64 / ARM64） | [飞牛版 2.3.1](https://github.com/d8349565/GridFlow/releases/tag/fnos-v2.3.1) | 在「应用中心 → 手动安装」选择对应架构的 FPK，再从飞牛桌面打开。 |

飞牛安装包声明的最低 fnOS 版本为 `1.1.3100`。FPK 为未签名调试包，安装时可能显示来源提示。[飞牛安装与构建说明](docs/fnos.md)

**第一次使用**，在首页点击「用示例体验汇总」，确认表头后点击「生成汇总结果」，再从结果页「保存到电脑」。

## 核心功能

- **批量汇总** 支持 `.xlsx`、`.xls` 和 CSV。可在原表框选单行或多行表头，把门店、月份等固定信息加成结果列，并保存规则供下次使用。
- **结果分析** 可筛选明细、定位异常、做分类统计和图表，支持导出多 Sheet Excel、CSV 和图表图片。
- **表格拆分** 可使用已有表格或汇总结果，按部门、门店等字段拆开。导出前可核对每组的行数和文件名。
- **批量重命名** 用 Excel 单元格、对照表和条件标签组成文件名。执行前可预览，处理后可查看记录和撤销。[重命名操作说明](docs/rename.md)

Windows 版在本机处理文件，更新时请保留工作区的 `data/`，实际路径可在「设置」查看。飞牛版使用 NAS 账号登录，数据按账号存放在 NAS，重命名处理上传的副本并提供 ZIP 下载。公式读取 Excel 已保存的计算结果。

## 源码开发

Windows 开发需要 Node.js 22.12+、Rust MSVC 和 C++ 工具链。[便携 C++ 工具链准备脚本](scripts/bootstrap-toolchain.ps1)

```powershell
npm ci
npm run desktop
```

`npm run release` 生成 Windows 便携包。[测试与性能验证](docs/validation.md)

## 许可

[MIT](LICENSE) · [第三方许可](THIRD_PARTY_NOTICES.md) · [变更日志](CHANGELOG.md)
