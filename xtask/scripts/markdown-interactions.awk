# Read the interaction guide, one literal libtest path suffix per table row.
# Keep the floor for each established section independent of the guide. New cases
# run immediately. Raise the floor when they become part of the contract.
BEGIN {
    FS = "[|]"
    n = split("HR=7 HRKEY=5 TASK=6 CHECK=5 HEAD=7 ITEM=5 NEST=5 BOUNDARY=4 PASTE=5 QUOTE=6 SPACE=5 PARA=9 INLINE=4 LINK=10 FENCE=6 MATH=4 TABLE=11 GRID=4 IMAGE=6 DRAWER=4 META=10 BODY=7 SELECT=6 COPY=5 IME=17 POPOVER=7 NAV=7 FRAME=11 MENU=5 UNDO=4 MODE=9 VIEW=4 LONG=7 TRACE=6", items, " ")
    for (i = 1; i <= n; i++) {
        split(items[i], pair, "=")
        minimum[pair[1]] = pair[2] + 0
    }
}
function fail(reason) {
    print FILENAME ":" FNR " [" id "] " reason > "/dev/stderr"
    failed = 1
}
function finish() {
    if (!id) return
    if (diagram != 1 || inside || !arrow) fail("Expected one Mermaid diagram with a transition")
    if (table != 2 || !rows || rows < minimum[id]) fail("Missing interaction cases")
}
{ sub(/\r$/, "") }
/^## / {
    finish()
    split($0, fields, " ")
    id = fields[2]
    if (id !~ /^[A-Z][A-Z0-9_]*$/ || seen[id]++) fail("Invalid or duplicate section")
    diagram = inside = arrow = table = rows = 0
    next
}
/^```mermaid$/ { diagram++; inside = 1; next }
/^```$/ && inside { inside = 0; next }
inside { if (/-->/) arrow++; next }
/^[|]/ {
    if (!id) fail("Missing interaction section")
    if (!table && $0 == "| 操作 | 观察点 | 回归用例 |") { table++; next }
    if (table == 1 && $0 == "| --- | --- | --- |") { table++; next }
    if (table != 2 || NF != 5 || $5 != "" || $2 !~ /[^ ]/ || $3 !~ /[^ ]/ ||
        $4 !~ /^ `[a-zA-Z_][a-zA-Z0-9_]*(::[a-zA-Z_][a-zA-Z0-9_]*)*` $/) {
        fail("Invalid interaction row")
        next
    }
    name = substr($4, 3, length($4) - 4)
    if (!cases[id, name]++) rows++
    if (!names[name]++) print name
}
END {
    finish()
    for (id in minimum) if (!seen[id]) fail("Missing interaction section")
    if (failed) exit 1
}
