# Plinth terminology

Use these terms consistently in code, tests and documentation. Interface labels can be shorter when the action and its target are clear.

## Files and editing

| Terms | When to use them |
| --- | --- |
| Workspace 工作区 · Folder 文件夹 | A workspace includes a root folder and can include other folders. A workspace search can find files in any of them. |
| Document 文档 · File 文件 | A document holds the text, selection and undo history. An untitled document may have no file yet. |
| File name 文件名 · Heading 标题 | In `trip.md` with the heading `# Spring`, a file name search matches `trip`. A heading search matches `Spring`. |
| Heading 标题 · Section 章节 | A heading is one block. Its section includes that heading, the body and any subsections up to the next heading of equal or higher rank. |
| Block handle 块手柄 · Block selection 块选区 | The handle is the control beside a block. The selection can include several blocks to move or format together. |

## Saving and recovery

| Terms | When to use them |
| --- | --- |
| Saved 已保存 · Draft backed up 草稿已备份 | A save writes changes to the file. A draft backup can preserve edits that have yet to reach the file. |
| Undo history 撤销历史 · Local version history 本地版本历史 | Undo steps through edits in the open document. Local version history lets writers browse and restore saved snapshots. |
| Recovery copy 恢复副本 | A separate copy of content at risk. For example, it can preserve the exact bytes of an external edit before an overwrite. |
