# Upload local images

Open **Settings → Images and Attachments → Image Upload** on desktop. Enable uploads, then choose **Image host → Add Image Host**. New profiles open for editing. For a saved profile, choose **Edit** to change the connection settings or manage credentials. **Test Upload** sends a real sample image to the selected service.

| Destination | Configuration |
| --- | --- |
| PicGo or PicList | Start the local HTTP service. The default port is 36677. Pick the host in that app. |
| GitHub | Set owner/repo and optionally a branch. Use a token with Contents read and write access for that repository. Each image creates a commit. Configure a public base URL for a private repository. |
| Alibaba Cloud OSS | Bucket, region such as cn-hangzhou, Access Key ID and secret. |
| Tencent Cloud COS | Bucket including APPID, region such as ap-guangzhou, SecretId and SecretKey. |
| Qiniu Kodo | Bucket, S3 region such as cn-east-1, key pair and a public domain. |
| Cloudflare R2 | Account ID, bucket, R2 S3 key pair and a public base URL. The signing region is auto. |
| Amazon S3 | Bucket, region such as us-east-1 and key pair. |
| Other S3-compatible service | HTTPS endpoint without a path, bucket, region and key pair. Uses path-style addressing. |
| HTTP API | Set an HTTPS endpoint, file field and JSON pointer. Use `/data/url` for a link nested under data and url. |
| Custom command | Provide an absolute executable path and an argument array such as `["upload","{file}"]`. Empty arguments pass only the temporary image path. Print one HTTPS link on the last nonempty line. |
| Uploader plugin | Import a local manifest by entering its absolute path. |

Object storage uses S3-compatible PUT requests and random names. A prefix such as `posts/2026` is optional. Use a public base URL to serve through a CDN. Plinth leaves access permissions unchanged. A successful write does not verify public access.

## Credentials and automatic uploads

Enter the destination and access key ID first. Copy the secret or token, select **Save from clipboard**, confirm, then clear the clipboard. Credentials use macOS Keychain, Windows Credential Manager or Linux Secret Service with secret-tool. There is no plaintext fallback. Remove the saved credential before changing destinations. Keep secrets out of endpoints, command arguments and manifests. Presets live in `image-uploaders.json` in the user configuration directory.

In a saved local Markdown document, right-click an image or use **Format → Image** for batch uploads. Automatic upload sends newly inserted images directly when enabled for the current profile. Use PNG, JPEG, GIF or WebP files in the workspace or standalone document directory. Configure copying to a local attachment folder for external files. Excluded, out-of-scope and busy-time insertions stay local.

Batches deduplicate files. Limits are 100 files, 128 MiB per batch, 20 MiB per file and 8 MiB per document. Cancel stops queued requests. Show Last Image Upload Result recovers links and offers retries for confirmed failures. Undo restores the note and leaves hosted files intact.

## Declarative uploader plugins

Importing a manifest snapshots its rules. Import it again to apply changes. Plugins send HTTPS multipart requests via POST or PUT. The default field is `file`, response pointer is `/url` and authentication uses Bearer or a custom X- header. Manifests cannot run scripts. Custom commands run with your permissions, so choose trusted programs only.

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
