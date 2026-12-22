# Print each Rust type that has more than `max` methods of its own. scripts/lint/methods.sh runs this program.
# Input: .rs files that rustfmt formatted, because the indentation shows where an impl and its methods end.
# A type is its name and the file that defines it, because two modules can each have a `Row`.
# An impl belongs to the nearest definition of that name in the module tree of its crate. The search starts from
# the module of the impl, or in the library from its `crate::` path. Methods of `impl Trait for X` do not count.
# The program does not resolve imports or the paths of other crates. When two types have the name of an impl and the
# type is not certain, it prints the impl and does not guess.

# module: split the module path of a file into parts, without mod.rs. The first part (src, tests or examples) is
# the crate.
function module(file, parts) {
	sub(/(\/mod)?\.rs$/, "", file)
	return split(file, parts, "/")
}
function definition(file, name,    here, there, n, m, d, list, count, same, best, bestsame, bestlength) {
	n = module(file, here)
	count = split(defined[here[1] " " name], list, " ")
	for (d = 1; d <= count; d++) {
		m = module(list[d], there)
		for (same = 0; same < n && same < m && here[same + 1] == there[same + 1]; same++);
		if (same > bestsame || (same == bestsame && m < bestlength)) { best = list[d]; bestsame = same; bestlength = m }
	}
	return (best == "" ? file : best) " " name
}
# target: the type of an inherent impl line, or "" for a trait impl or an impl with no body.
function target(line,    depth, i, c) {
	sub(/^ *(unsafe )?impl/, "", line)
	if (line ~ /^</) {
		for (i = 1; i <= length(line); i++) {
			c = substr(line, i, 1)
			if (c == "<") depth++
			if (c == ">" && substr(line, i - 1, 1) != "-" && --depth == 0) break
		}
		line = substr(line, i + 1)
	}
	if (line ~ / for / || line ~ /\{\}$/) return ""
	sub(/^ +/, "", line); sub(/[<{ ].*/, "", line)
	return line
}
# library: whether a `crate::` path in the file starts at src/lib.rs. A binary, a test and an example are crates too.
function library(file) { return file ~ /^src\// && file !~ /^src\/(main\.rs|bin\/)/ }
# unclear: whether an impl with this name, which can have a path, can be for another type than the nearest
# definition to `home`.
function unclear(file, home, name,    here, there, list, count, d, qualified, certain) {
	certain = name !~ /::/ || (name ~ /^crate::/ && library(file))
	qualified = sub(/.*::/, "", name); module(home, here)
	count = split(defined[here[1] " " name], list, " ")
	sub(/(\/mod)?\.rs$/, "", home)
	for (d = 1; d <= count; d++) {
		there = list[d]; sub(/(\/mod)?\.rs$/, "", there)
		if (certain && there == home) return 0
	}
	return count == 0 || (file " " name) in renamed || (count > 1 && (qualified || (file " " name) in imported))
}
FNR == 1 { type = ""; use = 0 }
/^ *(pub(\([^)]*\))? )?use / { use = 1 }
use {
	line = $0
	while (match(line, /[A-Za-z0-9_]+/)) {
		word = substr(line, RSTART, RLENGTH); line = substr(line, RSTART + RLENGTH)
		imported[FILENAME " " word]
		if (last == "as") renamed[FILENAME " " word]
		last = word
	}
	if (/;/) { use = 0; last = "" }
}
/^ *(pub(\([^)]*\))? )?(struct|enum|union) [A-Za-z0-9_]/ {
	name = $0; sub(/^ *(pub(\([^)]*\))? )?(struct|enum|union) /, "", name); sub(/[^A-Za-z0-9_].*/, "", name)
	split(FILENAME, path, "/"); key = path[1] " " name
	defined[key] = defined[key] " " FILENAME
}
type == "" && /^ *(unsafe )?impl[ <]/ {
	match($0, /^ */); indent = RLENGTH
	type = target($0); home = FILENAME
	if (type ~ /^crate::/ && library(FILENAME)) {
		home = type ~ /^crate::[^:]*$/ ? "crate::lib::" : type
		sub(/::[^:]*$/, ".rs", home); sub(/^crate/, "src", home); gsub(/::/, "/", home)
	}
	if (type != "") impls[FILENAME " " home " " type]
	sub(/.*::/, "", type)
	next
}
type != "" {
	match($0, /^ */)
	if (RLENGTH == indent && /^ *\}/) type = ""
	else if (RLENGTH == indent + 4 && /^ *(pub(\([^)]*\))? )?((const|async|unsafe|extern( "[^"]*")?) )*fn /) methods[home " " type]++
}
END {
	for (k in impls) {
		split(k, a, " ")
		if (unclear(a[1], a[2], a[3])) print a[1] " " a[3] ": move this impl to the file of its type"
	}
	for (k in methods) { split(k, a, " "); n[definition(a[1], a[2])] += methods[k] }
	for (k in n) if (n[k] > max) print k ": " n[k] " methods, the limit is " max
}
