# 上传本地图片

打开桌面版的「设置 → 图像与附件 → 图片上传」。启用后，在「当前图床 → 添加图床」中选择服务商，新配置会自动展开。选择已有图床后，点「编辑」可修改连接信息、管理凭证或删除配置。「测试上传」会向当前图床发送一张真实的示例图。

| 图床 | 需要填写的内容 |
| --- | --- |
| PicGo、PicList | 先启动本机 HTTP 服务。端口默认 36677，图床由该工具选择。 |
| GitHub | 填写 owner/repo 和分支，分支留空使用默认分支。令牌应仅授予目标仓库的 Contents 读写权限。每张图会产生一次提交。公开仓库可用返回的下载地址，私有仓库请配置可用的公开访问地址。 |
| 阿里云 OSS | 存储桶、区域（如 cn-hangzhou）、Access Key ID 和密钥。 |
| 腾讯云 COS | 带 APPID 的存储桶、区域（如 ap-guangzhou）、SecretId 和 SecretKey。 |
| 七牛云 Kodo | 存储桶、S3 区域（如 cn-east-1）、Access Key、Secret Key 和已绑定的公开域名。 |
| Cloudflare R2 | 账户 ID、存储桶、R2 S3 密钥对和公开访问地址。区域自动设为 auto。 |
| Amazon S3 | 存储桶、区域（如 us-east-1）和访问密钥对。 |
| 其他 S3 兼容服务 | 填 HTTPS 服务地址，不含路径和桶名。填写桶名、区域和密钥对。使用路径式寻址。 |
| HTTP API | 填 HTTPS 接口、文件字段和返回链接的 JSON 指针。例如接口返回 `{"data":{"url":"https://cdn.example.org/a.png"}}` 时填 `/data/url`。 |
| 自定义命令 | 填可执行文件绝对路径和参数数组。例如 `["upload","{file}"]`。留空时只传一个临时副本路径。最后一个非空输出行须为单个 HTTPS 链接。 |
| 上传插件 | 将下方格式的清单保存为本地 JSON 文件，填写其绝对路径并保存。 |

对象存储通过 S3 兼容接口写入随机文件名。路径前缀可以是 `posts/2026`。公开访问地址可带路径前缀，例如 `https://cdn.example.org/pictures`。程序不会修改桶的公开权限。写入成功不保证返回的链接可公开访问。

## 凭证和自动上传

先填目标和 Access Key ID。复制密钥或令牌，点击「从剪贴板保存」，确认后清理剪贴板。凭证保存在 macOS 钥匙串、Windows 凭据管理器或 Linux Secret Service（需要 secret-tool）。不会退回明文存储。更换目标前先移除原凭证。请勿把密钥写入参数、地址或插件文件。配置保存在用户配置目录的 `image-uploaders.json` 中。

在已保存的本地 Markdown 文档中，右键图片选择「上传图片」，或通过「格式 → 图像」批量上传。开启当前图床的自动上传后，新插入的图片会直接发送。仅支持工作区内或独立文档所在目录内的 PNG、JPEG、GIF 和 WebP。建议将外部图片复制到文档的附件目录。超出范围、被忽略或在其他任务上传期间插入的图片保留在本地，可稍后手动上传。

批量上传按文件去重。每批最多 100 张、合计 128 MiB，单张最多 20 MiB，文档最多 8 MiB。取消会停止后续请求。已经送出的图片可能仍保存在图床上。「查看上次图片上传结果」可复制链接和重试明确失败的项目。撤销会恢复本地链接，不会删除远端文件。

## 声明式上传插件

插件使用 HTTPS multipart 请求。保存时导入清单快照，后续修改文件需重新导入。支持 POST 和 PUT。默认文件字段为 `file`，默认返回指针为 `/url`。默认认证方式为 Bearer，也可使用 X- 开头的自定义请求头。清单不能执行脚本。自定义程序拥有你的系统权限，请单独核实来源。

```json
{
  "version": 1,
  "name": "Example",
  "endpoint": "https://images.example.org/upload",
  "method": "POST",
  "fileField": "image",
  "fields": { "folder": "notes" },
  "authHeader": "X-API-Key",
  "urlPointer": "/data/url"
}
```
