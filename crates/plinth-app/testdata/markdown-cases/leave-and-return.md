# 光标离开以后，哪些经历还影响下一键

先从普通列表写出一个新任务，再从同一份文档退回已有任务。标题和分隔线的例子检查怎样回到原文。

```plinth-case
{
  "title": "TASK 新任务退回列表，紧接着退格已有任务",
  "initial": "- 茶叶│\n- [ ] \n- 茶杯",
  "steps": [
    {"key":"Enter", "expect":"- 茶叶\n- │\n- [ ] \n- 茶杯"},
    {"paste":"[ ]", "expect":"- 茶叶\n- [ ]│\n- [ ] \n- 茶杯", "task":"pending"},
    {"key":"Space", "expect":"- 茶叶\n- [ ] │\n- [ ] \n- 茶杯", "task":"confirmed"},
    {"key":"Backspace", "expect":"- 茶叶\n- │\n- [ ] \n- 茶杯", "task":"none"},
    {"commit":"茶匙", "expect":"- 茶叶\n- 茶匙│\n- [ ] \n- 茶杯"},
    {"key":"ArrowDown", "expect":"- 茶叶\n- 茶匙\n- [ ] │\n- 茶杯"},
    {"key":"Backspace", "expect":"- 茶叶\n- 茶匙\n\n  │\n- 茶杯", "task":"none"},
    {"key":"Undo", "expect":"- 茶叶\n- 茶匙\n- [ ] │\n- 茶杯", "task":"none"}
  ]
}
```

```plinth-case
{
  "title": "HRKEY 替换后撤销，取消选择再改分隔线标记",
  "initial": "上文\n\n---\n\n下│文",
  "steps": [
    {"key":"ArrowUp", "expect":"上文\n\n⟦---⟧\n\n下文", "ruleSelected":true},
    {"key":"7", "expect":"上文\n\n7│\n\n下文", "ruleSelected":false},
    {"key":"Undo", "expect":"上文\n\n⟦---⟧\n\n下文", "ruleSelected":true},
    {"key":"Escape", "expect":"上文\n\n---│\n\n下文", "ruleSelected":false},
    {"key":"-", "expect":"上文\n\n----│\n\n下文", "ruleSelected":false}
  ]
}
```

```plinth-case
{
  "title": "ITEM 走回标题再回到新段，左移只经过手打空格",
  "initial": "1. 备水\n\n   ## 水温│\n\n   先温杯。\n2. 出汤",
  "steps": [
    {"key":"Enter", "expect":"1. 备水\n\n   ## 水温\n\n   │\n\n   先温杯。\n2. 出汤"},
    {"key":"ArrowLeft", "expect":"1. 备水\n\n   ## 水温│\n\n   \n\n   先温杯。\n2. 出汤"},
    {"key":"ArrowRight", "expect":"1. 备水\n\n   ## 水温\n\n   │\n\n   先温杯。\n2. 出汤"},
    {"key":"Space", "expect":"1. 备水\n\n   ## 水温\n\n    │\n\n   先温杯。\n2. 出汤"},
    {"key":"ArrowLeft", "expect":"1. 备水\n\n   ## 水温\n\n   │ \n\n   先温杯。\n2. 出汤"},
    {"commit":"茶", "expect":"1. 备水\n\n   ## 水温\n\n   茶│ \n\n   先温杯。\n2. 出汤"}
  ]
}
```
