# Read the interaction guide, one literal libtest path suffix per table row.
# Keep the floor for each established section independent of the guide. New cases
# run immediately. Raise the floor when they become part of the contract.
BEGIN {
    FS = "[|]"
    requested = split(toupper(topics), names_by_id, " ")
    for (i = 1; i <= requested; i++) want[names_by_id[i]] = 1

    minimum["HR"] = 10
    minimum["HRKEY"] = 9
    minimum["TASK"] = 9
    minimum["CHECK"] = 8
    minimum["HEAD"] = 12
    minimum["ITEM"] = 9
    minimum["COLUMN"] = 6
    minimum["JOIN"] = 8
    minimum["NEST"] = 7
    minimum["BOUNDARY"] = 4
    minimum["PASTE"] = 7
    minimum["QUOTE"] = 6
    minimum["SPACE"] = 5
    minimum["PARA"] = 10
    minimum["INLINE"] = 13
    minimum["LINK"] = 42
    minimum["NOTE"] = 22
    minimum["FENCE"] = 11
    minimum["MATH"] = 4
    minimum["TABLE"] = 13
    minimum["GRID"] = 4
    minimum["IMAGE"] = 6
    minimum["DRAWER"] = 4
    minimum["META"] = 10
    minimum["BODY"] = 9
    minimum["TEMPLATE"] = 19
    minimum["FIELD"] = 9
    minimum["SELECT"] = 6
    minimum["COPY"] = 9
    minimum["IME"] = 33
    minimum["POPOVER"] = 7
    minimum["NAV"] = 15
    minimum["FRAME"] = 14
    minimum["MENU"] = 8
    minimum["UNDO"] = 8
    minimum["MODE"] = 10
    minimum["VIEW"] = 17
    minimum["FOLLOW"] = 11
    minimum["LONG"] = 10
    minimum["TRACE"] = 10
}
function fail(reason) {
    print FILENAME ":" FNR " [" id "] " reason > "/dev/stderr"
    failed = 1
}
function finish() {
    if (!id) return
    if (diagram != 1 || inside || !arrow) fail("Expected one Mermaid diagram with a transition")
    if (table != 2 || !rows || (!prior && rows < minimum[id])) fail("Missing interaction cases")
    if (list) printf "%-10s %3d  %s\n", id, rows, title
}
# A comparison reads one historical blob from stdin, then the current guide.
# The old guide must have real diagrams and rows, but its minimums can differ.
FNR == 1 {
    finish()
    id = ""
    prior = compare && FILENAME == "-"
}
{ sub(/\r$/, "") }
/^## / {
    finish()
    split($0, fields, " ")
    id = fields[2]
    title = substr($0, length(id) + 5)
    if (id !~ /^[A-Z][A-Z0-9_]*$/ || seen[prior, id]++) fail("Invalid or duplicate section")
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
    if (cases[prior, id, name]++) next
    rows++
    if (compare) {
        binding = id " " name
        if (prior) {
            original[binding] = $0
            order[++total] = binding
        } else if (binding in original) {
            if (original[binding] != $0) {
                print "Updated row: " binding
                updated++
            }
            delete original[binding]
        } else added++
        next
    }
    if (!list && (!requested || want[id]) && !names[name]++) print name
}
END {
    finish()
    for (id in minimum) if (!seen[0, id]) fail("Missing interaction section")
    if (compare) {
        if (!total) fail("No previous interaction bindings")
        for (i = 1; i <= total; i++) if (order[i] in original) {
            print "Missing binding: " order[i] > "/dev/stderr"
            failed = 1
        }
        if (!failed) printf "Verified %d previous bindings, %d added, %d updated.\n", total, added, updated
    }
    for (topic in want) if (!seen[0, topic]) {
        printf "Unknown interaction topic: %s. Use --topics.\n", topic > "/dev/stderr"
        failed = 1
    }
    if (failed) exit 1
}
