# Read the interaction guide, one literal libtest path suffix per table row.
# Keep the floor for each established section independent of the guide. New cases
# run immediately. Raise the floor when they become part of the contract.
BEGIN {
    FS = "[|]"
    requested = split(toupper(topics), names_by_id, " ")
    for (i = 1; i <= requested; i++) want[names_by_id[i]] = 1
    n = split("HR=9 HRKEY=9 TASK=9 CHECK=8 HEAD=12 ITEM=9 COLUMN=6 JOIN=8 NEST=7 BOUNDARY=4 PASTE=7 QUOTE=6 SPACE=5 PARA=10 INLINE=10 LINK=27 NOTE=22 FENCE=7 MATH=4 TABLE=12 GRID=4 IMAGE=6 DRAWER=4 META=10 BODY=9 TEMPLATE=11 FIELD=9 SELECT=6 COPY=9 IME=30 POPOVER=7 NAV=12 FRAME=14 MENU=5 UNDO=8 MODE=9 VIEW=12 FOLLOW=11 LONG=7 TRACE=9", items, " ")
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
    if (list) printf "%-10s %3d  %s\n", id, rows, title
}
{ sub(/\r$/, "") }
/^## / {
    finish()
    split($0, fields, " ")
    id = fields[2]
    title = substr($0, length(id) + 5)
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
    if (!list && (!requested || want[id]) && !names[name]++) print name
}
END {
    finish()
    for (id in minimum) if (!seen[id]) fail("Missing interaction section")
    for (topic in want) if (!seen[topic]) {
        printf "Unknown interaction topic: %s. Use --topics.\n", topic > "/dev/stderr"
        failed = 1
    }
    if (failed) exit 1
}
