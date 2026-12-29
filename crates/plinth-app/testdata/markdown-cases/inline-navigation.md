# 在行首、行尾和内层格式之间续写

把光标从链接里的粗体移到链接外。两次打字应当落在不同位置。再换到子列表和代码中操作，换行符、引用标记和缩进需要分别保留。

```plinth-case
{
  "title": "LINK 内层粗体结束，外层引用还能接着写",
  "initial": "[**茶**│][x] 后\n\n[x]: /tea",
  "steps": [
    {"commit":"叶", "expect":"[**茶**叶│][x] 后\n\n[x]: /tea"},
    {"key":"ArrowRight", "expect":"[**茶**叶][x]│ 后\n\n[x]: /tea"},
    {"key":"7", "expect":"[**茶**叶][x]7│ 后\n\n[x]: /tea"},
    {"key":"Undo", "expect":"[**茶**叶][x]│ 后\n\n[x]: /tea"},
    {"key":"Redo", "expect":"[**茶**叶][x]7│ 后\n\n[x]: /tea"}
  ]
}
```

```plinth-case
{
  "title": "NAV 子项反选到行首，撤销后保留方向",
  "initial": "- 温壶\n  - **热水** 不要加满│",
  "steps": [
    {"key":"Shift+Home", "expect":"- 温壶\n  - ⟧**热水** 不要加满⟦"},
    {"key":"7", "expect":"- 温壶\n  - 7│"},
    {"key":"Undo", "expect":"- 温壶\n  - ⟧**热水** 不要加满⟦"},
    {"key":"ArrowLeft", "expect":"- 温壶\n  - │**热水** 不要加满"}
  ]
}
```

```plinth-case
{
  "title": "FENCE 引用里的代码有自己的大于号",
  "initial": "> ~~~\n>   > 闻香│\n> ~~~",
  "steps": [
    {"key":"Home", "expect":"> ~~~\n>   │> 闻香\n> ~~~"},
    {"key":"Home", "expect":"> ~~~\n>   │> 闻香\n> ~~~"},
    {"key":"7", "expect":"> ~~~\n>   7│> 闻香\n> ~~~"},
    {"key":"Undo", "expect":"> ~~~\n>   │> 闻香\n> ~~~"}
  ]
}
```
