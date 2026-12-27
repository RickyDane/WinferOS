//! `--help` and `--version`.
use crate::util::*;

const VERSIONS: [(&str, &str); 12] = [
    ("cat", "GNU coreutils) 9.7"), ("cut", "GNU coreutils) 9.7"), ("find", "GNU findutils) 4.10.0"), ("grep", "GNU grep) 3.11"),
    ("head", "GNU coreutils) 9.7"), ("ls", "GNU coreutils) 9.7"), ("nl", "GNU coreutils) 9.7"), ("sed", "GNU sed) 4.9"),
    ("sort", "GNU coreutils) 9.7"), ("tail", "GNU coreutils) 9.7"), ("uniq", "GNU coreutils) 9.7"), ("wc", "GNU coreutils) 9.7"),
];

/// Scripts look for "GNU" and a number at the end of the first line; the second one says what this is.
pub fn version() -> ! {
    let name = String::from_utf8_lossy(base(prog())).into_owned();
    let v = VERSIONS.iter().find(|v| v.0 == name).map_or("GNU)", |v| v.1);
    print(&format!("{name} (does what {v}\nWinferOS's own, written in Rust: https://github.com/RickyDane/WinferOS\n"))
}

pub fn help() -> ! {
    print(&text())
}

fn print(t: &str) -> ! {
    let Err(e) = write_all(1, t.as_bytes()) else { exit(0) };
    let (code, what) = match base(prog()) {
        b"sed" => (4, "couldn't flush stdout"),
        b"grep" | b"egrep" | b"fgrep" | b"sort" | b"ls" | b"dir" | b"vdir" => (2, "write error"),
        _ => (1, "write error"),
    };
    die(code, format!("{what}: {}", error_text(e)))
}

pub fn text() -> String {
    let name = String::from_utf8_lossy(base(prog())).into_owned();
    let (call, options) = match name.as_str() {
        "cat" => ("[OPTION]... [FILE]...", "-A -b -e -E -n -s -t -T -u -v"),
        "cut" => ("OPTION... [FILE]...", "-b LIST  -c LIST  -d DELIM  -f LIST  -n -s -z  --complement  --output-delimiter=STRING"),
        "find" => ("[-H] [-L] [-P] [path...] [expression]", "tests, actions and operators as in find(1), with -regex, -printf, -exec ... +, -delete and -newerXY"),
        "grep" => ("[OPTION]... PATTERNS [FILE]...", "-E -F -G -P  -e PATTERNS  -f FILE  -i -w -x -z -s -v  -m NUM  -b -n -H -h --label=LABEL  -o -q -a -I -r -R\n  --include=GLOB --exclude=GLOB --exclude-from=FILE --exclude-dir=GLOB  -L -l -c -T -Z  -A NUM -B NUM -C NUM\n  --group-separator=SEP --no-group-separator --color[=WHEN] --line-buffered --binary-files=TYPE -d ACTION -D ACTION"),
        "head" => ("[OPTION]... [FILE]...", "-c [-]NUM  -n [-]NUM  -q -v -z"),
        "ls" => ("[OPTION]... [FILE]...", "-a -A -b -B -c -C -d -D -f -F -g -G -h -H -i -I PATTERN -k -l -L -m -n -N -o -p -q -Q -r -R -s -S -t -T COLS -u -U -v -w COLS -x -X -Z -1\n  --author --block-size=SIZE --color[=WHEN] --file-type --format=WORD --full-time --group-directories-first --hide=PATTERN --hyperlink[=WHEN]\n  --indicator-style=WORD --quoting-style=WORD --si --sort=WORD --time=WORD --time-style=STYLE --zero"),
        "nl" => ("[OPTION]... [FILE]...", "-b STYLE  -d CC  -f STYLE  -h STYLE  -i NUMBER  -l NUMBER  -n FORMAT  -p  -s STRING  -v NUMBER  -w NUMBER"),
        "sed" => ("[OPTION]... {script-only-if-no-other-script} [input-file]...", "-n  -e script  -f script-file  -E -r  -i[SUFFIX]  -l N  -s -u -z  --debug --follow-symlinks --posix --sandbox"),
        "sort" => ("[OPTION]... [FILE]...", "-b -d -f -g -i -M -h -n -R -r -V --sort=WORD  -c -C -k KEYDEF -m -o FILE -s -S SIZE -t SEP -T DIR -u -z  --files0-from=F --parallel=N"),
        "tail" => ("[OPTION]... [FILE]...", "-c [+]NUM  -f -F  -n [+]NUM  --pid=PID  -q --retry  -s N  -v -z"),
        "uniq" => ("[OPTION]... [INPUT [OUTPUT]]", "-c -d -D  -f N  --all-repeated[=METHOD] --group[=METHOD]  -i -s N -u -z -w N"),
        _ => ("[OPTION]... [FILE]...", "-c -m -l -L -w  --files0-from=F  --total=WHEN"),
    };
    format!("Usage: {name} {call}\nWorks as GNU's {name}. Options:\n  {options}\n  --help --version\n")
}
