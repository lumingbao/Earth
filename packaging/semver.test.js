const assert = require("assert").strict;
const fs = require("fs");
const path = require("path");
const vm = require("vm");

function test(name, run) {
    run();
    console.log(`PASS: ${name}`);
}

const source = fs.readFileSync(path.join(__dirname, "semver.js"), "utf8");
const comparator = vm.createContext({});
vm.runInContext(source, comparator);
const compare = comparator.earthCompareVersions;

test("SemVer ordering includes numeric prereleases and stable transitions", () => {
    const ordered = [
        "0.5.0-alpha",
        "0.5.0-alpha.1",
        "0.5.0-alpha.beta",
        "0.5.0-beta",
        "0.5.0-beta.2",
        "0.5.0-beta.9",
        "0.5.0-beta.10",
        "0.5.0-beta.9007199254740992",
        "0.5.0-beta.9007199254740993",
        "0.5.0-beta.alpha",
        "0.5.0-rc.1",
        "0.5.0",
        "0.5.1-beta.1",
        "1.0.0",
    ];
    for (let i = 0; i < ordered.length; i++) {
        for (let j = 0; j < ordered.length; j++) {
            assert.equal(compare(ordered[i], ordered[j]), Math.sign(i - j));
        }
    }
});

test("build metadata has no precedence and invalid metadata fails closed", () => {
    assert.equal(compare("1.0.0+build2", "1.0.0+build1"), 0);
    assert.equal(compare("1.0.0-beta.2+build2", "1.0.0-beta.2+build1"), 0);
    assert.equal(compare("1.0.0-A", "1.0.0-a"), -1);
    for (const invalid of [
        "", "01.0.0", "1.0", "1.0.0.0", "1.0.0-beta.01", "1.0.0-",
        "1.0.0+", "1.0.0-beta..1", "1.0.0\n", " 1.0.0", null, undefined,
    ]) {
        assert.equal(compare(invalid, "1.0.0"), null);
        assert.equal(compare("1.0.0", invalid), null);
    }
});

function tokenizeNsisLine(rawLine) {
    const tokens = [];
    let i = 0;
    const n = rawLine.length;
    while (i < n) {
        while (i < n && (rawLine[i] === " " || rawLine[i] === "\t")) i++;
        if (i >= n || rawLine[i] === ";" || rawLine[i] === "#") break;
        const ch = rawLine[i];
        if (ch === '"' || ch === "'") {
            const quote = ch;
            i++;
            let buf = "";
            while (i < n && rawLine[i] !== quote) {
                buf += rawLine[i++];
            }
            assert.equal(rawLine[i], quote, `Unterminated quote in NSIS line: ${rawLine}`);
            i++;
            tokens.push({ value: buf, quoted: true });
        } else {
            let buf = "";
            while (i < n && rawLine[i] !== " " && rawLine[i] !== "\t") {
                buf += rawLine[i++];
            }
            tokens.push({ value: buf, quoted: false });
        }
    }
    return tokens;
}

function loadWindowsNsisFunctions() {
    const nsiPath = path.join(__dirname, "windows/installer.nsi");
    const nsiSource = fs.readFileSync(nsiPath, "utf8");
    const lines = nsiSource.split(/\r?\n/);
    const globals = new Set();
    const functions = new Map();
    let current = null;

    for (let idx = 0; idx < lines.length; idx++) {
        const tokens = tokenizeNsisLine(lines[idx]);
        if (tokens.length === 0) continue;
        const op = tokens[0].value;
        if (!current) {
            if (op === "Var") {
                globals.add("$" + tokens[1].value);
            } else if (op === "Function") {
                current = { name: tokens[1].value, body: [], labels: new Map() };
            }
            continue;
        }
        if (op === "FunctionEnd") {
            functions.set(current.name, current);
            current = null;
            continue;
        }
        if (tokens.length === 1 && !tokens[0].quoted && op.endsWith(":")) {
            current.labels.set(op.slice(0, -1), current.body.length);
            continue;
        }
        current.body.push({ line: idx + 1, op, args: tokens.slice(1) });
    }
    assert.equal(current, null, "Unclosed NSIS Function block");
    return { nsiSource, globals, functions };
}

function createNsisRunner(nsis, defines, hooks) {
    const vars = {};
    for (let i = 0; i <= 9; i++) {
        vars["$" + i] = `init_$${i}`;
        vars["$R" + i] = `init_$R${i}`;
    }
    for (const g of nsis.globals) vars[g] = "";
    const stack = [];
    const messages = [];

    function expand(token) {
        let s = token.value;
        s = s.replace(/\$\{([A-Za-z0-9_]+)\}/g, (_, k) => {
            assert.ok(Object.prototype.hasOwnProperty.call(defines, k), `Unknown NSIS define: ${k}`);
            return defines[k];
        });
        if (Object.prototype.hasOwnProperty.call(vars, s)) {
            return vars[s];
        }
        return s.replace(/\$[A-Za-z0-9_]+/g, m => (Object.prototype.hasOwnProperty.call(vars, m) ? vars[m] : m));
    }

    function evalCondition(args) {
        assert.equal(args.length, 3, `Expected 3-token condition, got ${args.map(a => a.value).join(" ")}`);
        const left = expand(args[0]);
        const op = args[1].value;
        const right = expand(args[2]);
        if (op === "==") return left.toLowerCase() === right.toLowerCase();
        if (op === "!=") return left.toLowerCase() !== right.toLowerCase();
        const li = parseInt(left, 10) || 0;
        const ri = parseInt(right, 10) || 0;
        if (op === "=") return li === ri;
        if (op === "<>") return li !== ri;
        if (op === "<") return li < ri;
        if (op === "<=") return li <= ri;
        if (op === ">") return li > ri;
        if (op === ">=") return li >= ri;
        throw new Error(`Unsupported NSIS LogicLib operator: ${op}`);
    }

    function buildStructure(body) {
        const ifStack = [];
        const whileStack = [];
        const links = new Map();
        for (let i = 0; i < body.length; i++) {
            const { op } = body[i];
            if (op === "${If}") {
                ifStack.push({ branches: [i], elseIdx: -1 });
            } else if (op === "${ElseIf}") {
                assert.ok(ifStack.length > 0, "Unexpected ${ElseIf}");
                ifStack[ifStack.length - 1].branches.push(i);
            } else if (op === "${Else}") {
                assert.ok(ifStack.length > 0, "Unexpected ${Else}");
                ifStack[ifStack.length - 1].elseIdx = i;
            } else if (op === "${EndIf}") {
                const frame = ifStack.pop();
                assert.ok(frame, "Unexpected ${EndIf}");
                frame.endIdx = i;
                for (const b of frame.branches) links.set(b, frame);
                if (frame.elseIdx >= 0) links.set(frame.elseIdx, frame);
            } else if (op === "${While}") {
                whileStack.push(i);
            } else if (op === "${EndWhile}") {
                const start = whileStack.pop();
                assert.ok(start !== undefined, "Unexpected ${EndWhile}");
                links.set(start, i);
                links.set(i, start);
            }
        }
        assert.equal(ifStack.length, 0, "Unbalanced ${If}/${EndIf}");
        assert.equal(whileStack.length, 0, "Unbalanced ${While}/${EndWhile}");
        return links;
    }

    const structures = new Map();
    for (const [name, fn] of nsis.functions.entries()) {
        structures.set(name, buildStructure(fn.body));
    }

    function evalConditionAt(body, idx) {
        let result = evalCondition(body[idx].args);
        let next = idx + 1;
        while (next < body.length && body[next].op === "${OrIf}") {
            result = result || evalCondition(body[next].args);
            next++;
        }
        return { result, bodyStart: next };
    }

    function execSystemCall(spec) {
        if (spec === "kernel32::CompareStringOrdinal(w r0, i -1, w r1, i -1, i 0) i .r2") {
            if (hooks.ordinalError) {
                vars.$2 = hooks.ordinalError;
                return;
            }
            const a = vars.$0;
            const b = vars.$1;
            const minLen = Math.min(a.length, b.length);
            let cmp = 0;
            for (let i = 0; i < minLen; i++) {
                const ca = a.charCodeAt(i);
                const cb = b.charCodeAt(i);
                if (ca !== cb) {
                    cmp = ca < cb ? -1 : 1;
                    break;
                }
            }
            if (cmp === 0 && a.length !== b.length) {
                cmp = a.length < b.length ? -1 : 1;
            }
            vars.$2 = cmp < 0 ? "1" : (cmp === 0 ? "2" : "3");
            return;
        }
        if (spec === "advapi32::RegGetValueW(p 0x80000001, w r3, w r4, i 0x00000002, p 0, w .r1, *i 1026 r2) i .r0") {
            assert.equal(vars.$3, "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Earth");
            assert.equal(vars.$4, "DisplayVersion");
            const res = hooks.regGetValue();
            vars.$0 = String(res.status);
            if (res.status === 0) {
                const raw = res.rawValue;
                const byteLen = (raw.length + 1) * 2;
                if (byteLen > 1026) {
                    vars.$0 = "234";
                    vars.$2 = String(byteLen);
                    return;
                }
                const nulIdx = raw.indexOf("\0");
                vars.$1 = nulIdx >= 0 ? raw.slice(0, nulIdx) : raw;
                vars.$2 = String(byteLen);
            }
            return;
        }
        throw new Error(`Unexpected System::Call: ${spec}`);
    }

    function callFn(name) {
        const fn = nsis.functions.get(name);
        assert.ok(fn, `Missing NSIS function: ${name}`);
        const links = structures.get(name);
        const body = fn.body;
        let ip = 0;
        let steps = 0;
        while (ip < body.length) {
            assert.ok(++steps < 200000, `Infinite loop in NSIS function ${name}`);
            const ins = body[ip];
            const { op, args } = ins;
            if (op === "Push") {
                stack.push(expand(args[0]));
                ip++;
            } else if (op === "Pop") {
                assert.ok(stack.length > 0, `Stack underflow on Pop in ${name}:${ins.line}`);
                vars[args[0].value] = stack.pop();
                ip++;
            } else if (op === "Exch") {
                if (args.length === 0) {
                    assert.ok(stack.length >= 2, `Stack underflow on Exch in ${name}:${ins.line}`);
                    const a = stack[stack.length - 1];
                    stack[stack.length - 1] = stack[stack.length - 2];
                    stack[stack.length - 2] = a;
                } else {
                    assert.ok(stack.length >= 1, `Stack underflow on Exch var in ${name}:${ins.line}`);
                    const k = args[0].value;
                    const tmp = vars[k];
                    vars[k] = stack[stack.length - 1];
                    stack[stack.length - 1] = tmp;
                }
                ip++;
            } else if (op === "StrCpy") {
                const dst = args[0].value;
                const src = expand(args[1]);
                const maxLenRaw = args.length >= 3 ? expand(args[2]) : "";
                const startRaw = args.length >= 4 ? expand(args[3]) : "0";
                const start = parseInt(startRaw, 10) || 0;
                const sliced = start >= 0 ? src.slice(start) : src.slice(Math.max(0, src.length + start));
                if (maxLenRaw === "") {
                    vars[dst] = sliced;
                } else {
                    const maxLen = parseInt(maxLenRaw, 10);
                    vars[dst] = maxLen >= 0 ? sliced.slice(0, maxLen) : sliced.slice(0, Math.max(0, sliced.length + maxLen));
                }
                ip++;
            } else if (op === "StrLen") {
                vars[args[0].value] = String(expand(args[1]).length);
                ip++;
            } else if (op === "IntOp") {
                const dst = args[0].value;
                const a = parseInt(expand(args[1]), 10) || 0;
                const sym = args[2].value;
                const b = parseInt(expand(args[3]), 10) || 0;
                if (sym === "+") vars[dst] = String((a + b) | 0);
                else if (sym === "-") vars[dst] = String((a - b) | 0);
                else if (sym === "*") vars[dst] = String(Math.imul(a, b));
                else throw new Error(`Unsupported IntOp ${sym}`);
                ip++;
            } else if (op === "Call") {
                callFn(args[0].value);
                ip++;
            } else if (op === "Goto") {
                const target = fn.labels.get(args[0].value);
                assert.ok(target !== undefined, `Unknown Goto label ${args[0].value} in ${name}`);
                ip = target;
            } else if (op === "${If}") {
                const frame = links.get(ip);
                const { result, bodyStart } = evalConditionAt(body, ip);
                if (result) {
                    ip = bodyStart;
                } else {
                    const nextBranch = frame.branches.length > 1 ? frame.branches[1] :
                        (frame.elseIdx >= 0 ? frame.elseIdx : frame.endIdx);
                    ip = nextBranch;
                }
            } else if (op === "${ElseIf}") {
                const frame = links.get(ip);
                const bi = frame.branches.indexOf(ip);
                // If we fell through from a taken earlier branch, jump to EndIf.
                // Determine whether we jumped here by checking previous instruction isn't falling through:
                // Actually handle branch-end jumps when encountering ${ElseIf}/${Else} via a branch marker:
                const { result, bodyStart } = evalConditionAt(body, ip);
                if (result) {
                    ip = bodyStart;
                } else {
                    const nextBranch = bi + 1 < frame.branches.length ? frame.branches[bi + 1] :
                        (frame.elseIdx >= 0 ? frame.elseIdx : frame.endIdx);
                    ip = nextBranch;
                }
            } else if (op === "${Else}" || op === "${EndIf}" || op === "${OrIf}") {
                ip++;
            } else if (op === "${While}") {
                const endIdx = links.get(ip);
                const { result, bodyStart } = evalConditionAt(body, ip);
                ip = result ? bodyStart : endIdx + 1;
            } else if (op === "${EndWhile}") {
                ip = links.get(ip);
            } else if (op === "System::Call") {
                execSystemCall(expand(args[0]));
                ip++;
            } else if (op === "MessageBox") {
                messages.push(expand(args[1]));
                ip++;
            } else if (op === "Abort") {
                const err = new Error("NSIS_ABORT");
                err.isAbort = true;
                throw err;
            } else {
                throw new Error(`Unsupported NSIS instruction ${op} at ${name}:${ins.line}`);
            }

            // When executing inside a taken ${If}/${ElseIf} branch and reaching the next ${ElseIf}/${Else}, jump to ${EndIf}.
            if (ip < body.length && (body[ip].op === "${ElseIf}" || body[ip].op === "${Else}")) {
                const targetFrame = links.get(ip);
                if (targetFrame && ip > 0 && body[ip - 1].op !== "${If}" && body[ip - 1].op !== "${ElseIf}" && body[ip - 1].op !== "${OrIf}") {
                    // Only jump to EndIf if we arrived sequentially from the previous line (i.e. end of a taken branch)
                    if (ins.op !== "${If}" && ins.op !== "${ElseIf}") {
                        ip = targetFrame.endIdx + 1;
                    }
                }
            }
        }
    }

    return { vars, stack, messages, callFn };
}

const nsis = loadWindowsNsisFunctions();

function nsisCompare(installed, offered, hooks = {}) {
    const runner = createNsisRunner(nsis, { VERSION: offered, UNINSTALL_KEY: "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Earth" }, hooks);
    runner.stack.push(installed);
    runner.stack.push(offered);
    runner.callFn("EarthCompareSemVer");
    assert.equal(runner.stack.length, 1, "EarthCompareSemVer must leave exactly 1 return value");
    const out = runner.stack.pop();
    for (let i = 0; i <= 7; i++) {
        assert.equal(runner.vars["$" + i], `init_$${i}`, `Register $${i} clobbered`);
    }
    return out === "ERR" ? null : parseInt(out, 10);
}

function windowsCheck(installed, offered, options = {}) {
    const runner = createNsisRunner(
        nsis,
        { VERSION: offered, UNINSTALL_KEY: "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Earth" },
        {
            ordinalError: options.ordinalError || null,
            regGetValue: () => {
                if (options.regStatus !== undefined) {
                    return { status: options.regStatus };
                }
                if (installed === undefined) {
                    return { status: 2 }; // ERROR_FILE_NOT_FOUND
                }
                return { status: 0, rawValue: installed };
            },
        }
    );
    let aborted = false;
    try {
        runner.callFn("CheckInstalledVersion");
    } catch (err) {
        if (!err.isAbort) throw err;
        aborted = true;
    }
    if (!aborted) {
        assert.equal(runner.stack.length, 0, "CheckInstalledVersion leaked stack items");
        for (let i = 0; i <= 4; i++) {
            assert.equal(runner.vars["$" + i], `init_$${i}`, `Register $${i} clobbered`);
        }
        return { code: 0, messages: runner.messages };
    }
    const msg = runner.messages[runner.messages.length - 1] || "";
    const code = msg.includes("Downgrade cancelled") ? 2 : 3;
    return { code, messages: runner.messages };
}

test("Windows NSIS installer has no Windows Script Host dependency", () => {
    assert.ok(!/cscript\.exe/i.test(nsis.nsiSource), "installer.nsi must not invoke cscript.exe");
    assert.ok(!/wscript/i.test(nsis.nsiSource), "installer.nsi must not reference WScript");
    assert.ok(!/earth-semver\.js/i.test(nsis.nsiSource), "installer.nsi must not extract earth-semver.js");
    assert.ok(!/VERSION_CHECK_SCRIPT/.test(nsis.nsiSource), "installer.nsi must not require VERSION_CHECK_SCRIPT");
    assert.ok(nsis.nsiSource.includes("advapi32::RegGetValueW"), "installer.nsi must read registry via RegGetValueW");
    assert.ok(nsis.nsiSource.includes("kernel32::CompareStringOrdinal"), "installer.nsi must compare strings via CompareStringOrdinal");
});

test("Windows NSIS SemVer comparator matches JS SemVer comparator across full matrix", () => {
    const ordered = [
        "0.5.0-alpha",
        "0.5.0-alpha.1",
        "0.5.0-alpha.beta",
        "0.5.0-beta",
        "0.5.0-beta.2",
        "0.5.0-beta.9",
        "0.5.0-beta.10",
        "0.5.0-beta.9007199254740992",
        "0.5.0-beta.9007199254740993",
        "0.5.0-beta.alpha",
        "0.5.0-rc.1",
        "0.5.0",
        "0.5.1-beta.1",
        "1.0.0",
    ];
    for (let i = 0; i < ordered.length; i++) {
        for (let j = 0; j < ordered.length; j++) {
            assert.equal(nsisCompare(ordered[i], ordered[j]), Math.sign(i - j), `${ordered[i]} vs ${ordered[j]}`);
        }
    }
    assert.equal(nsisCompare("1.0.0+build2", "1.0.0+build1"), 0);
    assert.equal(nsisCompare("1.0.0+build-1", "1.0.0+-a"), 0);
    assert.equal(nsisCompare("1.0.0+001", "1.0.0+002"), 0);
    assert.equal(nsisCompare("1.0.0-0a", "1.0.0-0a"), 0);
    assert.equal(nsisCompare("1.0.0-beta.2+build2", "1.0.0-beta.2+build1"), 0);
    assert.equal(nsisCompare("1.0.0-A", "1.0.0-a"), -1);
    assert.equal(nsisCompare("1.0.0--", "1.0.0-0"), 1); // non-numeric "-" > numeric "0"
    assert.equal(nsisCompare("1.0.0--a", "1.0.0-0a"), -1); // ASCII "-" (45) < "0" (48)
    const maxValid = "1.0.0+" + "a".repeat(506);
    assert.equal(maxValid.length, 512);
    assert.equal(nsisCompare(maxValid, "1.0.0"), 0);
    const tooLong = "1.0.0+" + "a".repeat(507);
    assert.equal(tooLong.length, 513);
    assert.equal(nsisCompare(tooLong, "1.0.0"), null);

    for (const invalid of [
        "", "01.0.0", "1.00.0", "1.0.01", "1.0", "1.0.0.0", "1.0.0-beta.01",
        "1.0.0-", "1.0.0+", "1.0.0-+a", "1.0.0+a+b", "1.0.0-beta..1",
        "1.0.0-.a", "1.0.0-a.", "1.0.0+a..b", "1.0.0+.a", "1.0.0+a.",
        "1.0.0\n", " 1.0.0", "1.0.0 ", "\uFF11.0.0", "1.0.0\u200B",
    ]) {
        assert.equal(nsisCompare(invalid, "1.0.0"), null, `Expected invalid: ${JSON.stringify(invalid)}`);
        assert.equal(nsisCompare("1.0.0", invalid), null, `Expected invalid: ${JSON.stringify(invalid)}`);
    }
});

test("Windows NSIS CheckInstalledVersion enforces downgrade guard and fails closed on errors", () => {
    assert.equal(windowsCheck("0.5.0-beta.10", "0.5.0-beta.2").code, 2);
    assert.equal(windowsCheck("0.5.0", "0.5.0-rc.1").code, 2);
    assert.equal(windowsCheck("0.5.0-rc.1", "0.5.0-beta.10").code, 2);
    assert.equal(windowsCheck("0.5.0-beta.2", "0.5.0-beta.10").code, 0);
    assert.equal(windowsCheck("0.5.0-rc.1", "0.5.0").code, 0);
    assert.equal(windowsCheck("0.5.0+old", "0.5.0+new").code, 0);
    assert.equal(windowsCheck("0.5.0", "0.5.0").code, 0);
    assert.equal(windowsCheck(undefined, "0.5.0").code, 0); // ERROR_FILE_NOT_FOUND
    assert.equal(windowsCheck(undefined, "0.5.0", { regStatus: 3 }).code, 0); // ERROR_PATH_NOT_FOUND
    assert.equal(windowsCheck("invalid", "0.5.0").code, 3);
    assert.equal(windowsCheck("", "0.5.0").code, 3);
    assert.equal(windowsCheck("0.5.0\0evil", "0.5.0").code, 3); // embedded NUL rejected
    assert.equal(windowsCheck("1.0.0+" + "a".repeat(507), "0.5.0").code, 3); // ERROR_MORE_DATA (>512 chars)
    assert.equal(windowsCheck(undefined, "0.5.0", { regStatus: 5 }).code, 3); // ERROR_ACCESS_DENIED
    assert.equal(windowsCheck(undefined, "0.5.0", { regStatus: 1630 }).code, 3); // ERROR_UNSUPPORTED_TYPE
    assert.equal(windowsCheck(undefined, "0.5.0", { regStatus: "error" }).code, 3); // System::Call error
    assert.equal(windowsCheck("0.5.0", "0.5.0", { ordinalError: "0" }).code, 3); // CompareStringOrdinal error
});

function macosCheck(installed, offered, readError = false) {
    const template = fs.readFileSync(path.join(__dirname, "macos/Distribution.xml"), "utf8");
    const rendered = template.replace("__VERSION_CHECK_SCRIPT__", source).split("__VERSION__").join(offered);
    const script = rendered.match(/<script><!\[CDATA\[([\s\S]*?)\]\]><\/script>/)[1];
    const context = vm.createContext({
        system: {
            files: {
                fileExistsAtPath: value => {
                    assert.equal(value, "/Applications/Earth.app");
                    return installed !== undefined;
                },
                plistAtPath: value => {
                    assert.equal(value, "/Applications/Earth.app/Contents/Info.plist");
                    if (readError) throw new Error("Unreadable plist");
                    return installed;
                },
            },
        },
        my: { result: {} },
    });
    vm.runInContext(script, context);
    return context.earthInstallationCheck();
}

test("macOS installation-check enforces full signed version and legacy fallback", () => {
    const plist = value => ({ EarthVersion: value, CFBundleShortVersionString: "0.5.0" });
    assert.equal(macosCheck(plist("0.5.0-beta.10"), "0.5.0-beta.2"), false);
    assert.equal(macosCheck(plist("0.5.0"), "0.5.0-rc.1"), false);
    assert.equal(macosCheck(plist("0.5.0-beta.2"), "0.5.0-beta.10"), true);
    assert.equal(macosCheck(plist("0.5.0-rc.1"), "0.5.0"), true);
    assert.equal(macosCheck(plist("0.5.0+old"), "0.5.0+new"), true);
    assert.equal(macosCheck({ CFBundleShortVersionString: "0.4.0" }, "0.5.0"), true);
    assert.equal(macosCheck(plist(""), "0.5.0"), false);
    assert.equal(macosCheck({}, "0.5.0"), false);
    assert.equal(macosCheck({}, "0.5.0", true), false);
    assert.equal(macosCheck(undefined, "0.5.0"), true);
});
