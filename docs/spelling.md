# Offline spelling on desktop

[简体中文](zh-CN/spelling.md)

Enable **English Spell Check** in Settings to underline possible spelling mistakes in editable Markdown and plain text. Source and live views share one offline American English dictionary. The interface language and words learned by the operating system do not change the results. British variants such as *colour* and *favourite* may be underlined.

Right-click an underlined word to replace that occurrence or choose **Add to Dictionary**. Undo once to restore a replacement. To remove an exception, edit the comma-separated **Custom Dictionary** in Settings. It also protects the word from automatic correction.

**Check Document Now** enables checking, skips the typing delay and moves to the next issue. If the dictionary cannot load, use this command to retry. For documents with more than 8,192 issues, only the first 8,192 are shown.

**Auto-Correct Spelling** is a separate option. It uses a short list of common typing mistakes when you finish a word. Suggestions never trigger automatic edits. Both options default to off. Checking alone leaves typed and saved text unchanged.

The existing settings are `markdown.spellCheck`, `markdown.spellAutoCorrect` and `markdown.spellCheckDictionary`. The browser edition uses its compact word list. See [NOTICE](../NOTICE) for the dictionary source and redistribution terms.
