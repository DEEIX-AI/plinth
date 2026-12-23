```mermaid
flowchart TB
    subgraph G1["组件 A"]
        direction TB
        N1["组件 B"]
        N2["组件 C"]
        N3["组件 D"]
    end

    subgraph G2["组件 E"]
        direction TB
        subgraph G3["组件 F"]
            N4["组件 G"]
        end
        subgraph G4["组件 H"]
            N5["组件 I"]
        end
        subgraph G5["组件 J"]
            N6["组件 K"]
        end
    end

    N1 ==>|"操作 1"| G3
    N1 ==>|"操作 1"| G4
    N1 ==>|"操作 1"| G5
    N2 ==>|"操作 2"| N4
    N2 ==>|"操作 3"| N3
    N3 -->|"操作 4"| G4
    N3 -->|"操作 4"| G5
```
