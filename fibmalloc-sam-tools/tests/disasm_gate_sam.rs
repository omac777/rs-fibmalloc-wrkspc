// Rust replacement for the retired `scripts/gen-rlib-dis-sam.sh` census.
//
// The engine lives in `src/disasm.rs`, pulled in by path rather than through the library because it uses
// `std::process` while the shipped crate is `no_std`. Same convention as the landed citation gates.
//
// Individual assertions are selectable by name:
//
//     cargo test -p fibmalloc-sam-tools --test disasm_gate_sam -- disasm_fence_census_gate_sam
//
// # This gate is not hermetic
//
// It runs an external disassembler (`llvm-objdump`, falling back to `objdump`) and parses that tool's text. There is
// no way around the dependency: instruction semantics come from a disassembler, and re-implementing a RISC-V decoder
// here would just be a second disassembler with less coverage. What the gate does instead is state the tool, the
// version it reported, and the fact that the numbers are a property of this build rather than of the source. The
// recorded artefact under `docs-sam/data/` was generated from a differently-named rlib and its counts differ by
// nearly a factor of two, which is exactly why counts are reported and only source-level facts are pinned.
//
// # What is pinned, and why those facts and not the counts
//
// * The two explicit `fence(Ordering::SeqCst)` expressions in the gate module, counted from the source text rather
//   than from the binary. This bullet used to claim three emitted `fence rw,rw` sites and to call that number a
//   claim about the source rather than about inlining. U7a falsified it: adding three gated `Arena` entry points
//   took the emitted count to 6 without touching a line of fence code, because `Gate::acquire`'s barrier is copied
//   into each inlined body. The source expression count is what is pinned now; emitted sites are checked for
//   provenance (gate or arena only) and one-per-section instead of by total.
// * No `fence.tso` anywhere. An earlier document attributed one to a compare-and-swap, which was wrong: a CAS lowers
//   to `lr.d.aq` / `sc.d.rl` with the ordering in the LR/SC bits and no separate fence.
// * `pause` is excluded from the ordering census, and the tool's own printed text is reported as disagreeing with
//   that exclusion. The disagreement is measured from the output rather than assumed from the tool's name, so a
//   future LLVM that stops printing `fence w, 0` shows up as a changed row instead of a broken gate.

// The engine is a module of the tools crate, so this gate asserts against the same compilation the CLI links.
use fibmalloc_sam_tools::disasm;

use disasm::{
    Dis, FenceKind, KNOWN_ENCODINGS, Line, Tool, decode_fence, fields, line, printed_agrees,
    scan_recorded,
};

/// The three gate functions the census is about, as name fragments rather than full mangled section names. The
/// mangle carries a hash that changes with the toolchain, so a whole-name literal would break on a rebuild without
/// anything about the code changing.
const GATE_SECTIONS: &[&str] = &[
    "Gate7acquire",
    "try_acquire_exclusive",
    "exclusive_with_barrier_result",
];

// ------------------------------------------------------- decoding: the part that must be right regardless of tools

/// The encodings this repository publishes must decode to the forms they are labelled as.
///
/// Checked from the bit layout rather than from a table lookup, so a wrong published value fails here. The
/// near-miss cases matter more than the good ones: `0x0340000f` is a legal `fence rw, o` because bit 2 of the
/// successor set is the device-order bit, and an earlier revision of the encoding document published that shape as
/// `fence.tso`. A decoder that bucketed it with the SeqCst fence would have agreed with the document and been wrong
/// about the instruction set.
#[test]
fn disasm_known_encodings_decode_from_their_bits_sam() {
    for (word, want) in KNOWN_ENCODINGS {
        let got = decode_fence(*word);
        assert_eq!(
            got, *want,
            "word {word:#010x} decodes to {got:?}, documented as {want:?}"
        );
    }
    // The pause word specifically: fm=0, pred=W, succ=empty. The empty successor set is what makes it not an
    // ordering operation, and it is visible in the fields rather than in any name.
    let f = fields(0x0100_000f).expect("opcode 0x0f is a FENCE-class word");
    assert_eq!(
        (f.fm, f.pred, f.succ),
        (0, 0b0001, 0b0000),
        "pause is pred=W, succ=empty, got {f:?}"
    );
    assert_eq!(f.reserved, 0, "a real fence leaves bits 19:12 clear");
    assert!(
        !decode_fence(0x0100_000f).is_ordering(),
        "a word with an empty successor set orders nothing"
    );

    // The two documented near misses, which must not be folded into a neighbouring bucket.
    assert_eq!(
        decode_fence(0x0340_000f),
        FenceKind::Other,
        "fence rw, o is not the SeqCst fence"
    );
    assert_eq!(
        decode_fence(0x8340_000f),
        FenceKind::Other,
        "fm=8 with the device-order bit is not FENCE.TSO"
    );
    // fence.i shares the opcode but differs in funct3, so it must not be read as a data fence.
    assert_eq!(
        decode_fence(0x0000_100f),
        FenceKind::Other,
        "fence.i is not a data fence"
    );
    // A word with a non-zero rd is not a FENCE at all in the sense this census means.
    assert_eq!(
        decode_fence(0x0330_070f),
        FenceKind::Other,
        "a set rd field rules the form out"
    );
    // And something from a different opcode class must be excluded outright, not counted as Other.
    assert_eq!(
        decode_fence(0x00a5_88b3),
        FenceKind::NotFence,
        "an ADD is not a FENCE-class word"
    );
    assert_eq!(
        decode_fence(0x0000_0013),
        FenceKind::NotFence,
        "a NOP is not a FENCE-class word"
    );
}

/// The classification must depend on the encoding and not on what any tool chose to call it.
///
/// Both spellings of the pause word are accepted because both are correct readings of the same instruction: LLVM
/// names the form (`fence w, 0`) and GNU names the extension alias (`pause`). A test that treated one as a failure
/// would make the census depend on which binary ran.
#[test]
fn disasm_printed_spelling_never_changes_the_classification_sam() {
    let word = 0x0100_000f;
    for spelling in ["fence\tw, 0", "fence w, 0", "pause"] {
        assert_eq!(
            decode_fence(word),
            FenceKind::Pause,
            "{spelling:?} is the same instruction"
        );
        assert!(
            printed_agrees(spelling, FenceKind::Pause),
            "{spelling:?} is a legitimate rendering of the pause encoding"
        );
    }
    // LLVM and GNU also differ in whether they put a space after the comma on the real fences. Both are agreement.
    assert!(
        printed_agrees("fence\trw, rw", FenceKind::RwRw),
        "LLVM spacing must read as agreement"
    );
    assert!(
        printed_agrees("fence\trw,rw", FenceKind::RwRw),
        "GNU spacing must read as agreement"
    );
    // A tool that printed the wrong operands for the word is the case worth catching.
    assert!(
        !printed_agrees("fence\trw, w", FenceKind::RwRw),
        "mismatched operands must be reported"
    );
    assert!(
        !printed_agrees("add", FenceKind::RwRw),
        "a different mnemonic must be reported"
    );
}

// ------------------------------------------------------- the grammar, proved against recorded text

/// The parser's own correctness, checked on captured output so it does not depend on a binary being installed.
///
/// This is the part of a tool-driven gate that must never be trusted to the tool. The retired generator took field
/// 3 of a text line, so a column change silently turned a measurement into a different number. Here each line shape
/// is named, and a line that matches no rule is counted rather than dropped.
#[test]
fn disasm_grammar_reads_every_recorded_line_shape_sam() {
    // Recorded with the exact byte layout llvm-objdump emits: a tab between the encoding and the mnemonic.
    let text = "\
lib.rlib(some.cgu.o):\tfile format elf64-littleriscv

Disassembly of section .text._RNvMNtCs1_4crateNtB2_4Gate21try_acquire_exclusive:

0000000000000000 <_RNvMNtCs1_4crateNtB2_4Gate21try_acquire_exclusive>:
       0: 4685         \tli\ta3, 0x1
       2: ffc57593     \tandi\ta1, a0, -0x4
       6: 0330000f     \tfence\trw, rw
       a: 0100000f     \tfence\tw, 0
       e: 0230000f     \tfence\tr, rw
      12: a001         \tj\t0x12 <_RNvMNtCs1_4crateNtB2_4Gate21try_acquire_exclusive+0x12>
      14: 00a588b3     \tadd\ta7, a1, a0

Disassembly of section .text._RNvMNtCs1_4crateNtB5_5Owner3new:

0000000000000000 <.Lpcrel_hi3>:
      20: 0310000f     \tfence\trw, w
";
    let d = scan_recorded(text, None).expect("recorded output must parse");

    // Line classification, one case per shape, including the two that look alike.
    assert_eq!(
        line("lib.rlib(some.cgu.o):\tfile format elf64-littleriscv"),
        Line::Member {
            member: "some.cgu.o",
            format: "elf64-littleriscv"
        },
        "a member banner must yield the member name, not the path"
    );
    assert!(
        matches!(
            line("Disassembly of section .text.foo:"),
            Line::Section { name: ".text.foo" }
        ),
        "a section banner must be separated from a label"
    );
    assert!(
        matches!(
            line("0000000000000000 <sym>:"),
            Line::Label {
                addr: 0,
                symbol: "sym"
            }
        ),
        "a label line must not be mistaken for an instruction"
    );
    // A compressed instruction is 4 hex digits and must still parse, or the instruction denominator is wrong.
    assert!(
        matches!(
            line("       0: 4685         \tli\ta3, 0x1"),
            Line::Instr {
                addr: 0,
                word: 0x4685,
                ..
            }
        ),
        "a 2-byte instruction must parse"
    );
    // Something that is neither must be Other, not silently ignored.
    assert!(matches!(
        line("some unexpected text"),
        Line::Other("some unexpected text")
    ));

    // Census: three FENCE words in the first body, one in the second, pause included in the population.
    assert_eq!(
        d.members,
        vec!["some.cgu.o".to_string()],
        "the member list drives attribution"
    );
    assert_eq!(d.sections, 2, "both section banners must be seen");
    assert_eq!(
        d.all_sections.len(),
        2,
        "every announced section must be recorded"
    );
    assert_eq!(d.labels, 2, "both symbol labels must be counted");
    assert_eq!(
        d.instructions, 8,
        "every instruction line must be counted, fences or not: got {}",
        d.instructions
    );
    // Grammar coverage: every line of the fixture is classified, and the tally adds up to the line count. A census
    // that silently ignored half its input would otherwise look identical to one that read all of it.
    let shapes = &d.by_line_kind;
    assert_eq!(shapes["member"], 1, "one member banner: {shapes:?}");
    assert_eq!(shapes["section"], 2, "two section banners: {shapes:?}");
    assert_eq!(shapes["label"], 2, "two labels: {shapes:?}");
    assert_eq!(shapes["instr"], 8, "eight instruction lines: {shapes:?}");
    assert_eq!(shapes["other"], 4, "four blank separator lines: {shapes:?}");
    let classified: usize = shapes.values().sum();
    assert_eq!(
        classified, 17,
        "every line of the fixture must be accounted for: {shapes:?}"
    );
    // The coverage figure is compared against the input length inside the engine, and the reported line count must
    // agree with what the caller can see, or the audit line describes a different file than the one parsed.
    assert_eq!(
        d.source_lines,
        text.lines().count(),
        "the census must state the input's own line count"
    );
    assert_eq!(d.count_kind(FenceKind::RwRw), 1);
    assert_eq!(d.count_kind(FenceKind::Pause), 1);
    assert_eq!(d.count_kind(FenceKind::RRw), 1);
    assert_eq!(d.count_kind(FenceKind::RwW), 1);
    assert_eq!(
        d.fences.len(),
        4,
        "the FENCE-opcode population must be all four words"
    );
    // Pause is in the population but not in the ordering census, which is the whole point of the split.
    assert_eq!(
        d.ordering().count(),
        3,
        "pause must be excluded from the ordering census"
    );
    assert_eq!(
        d.printed_fence_total(),
        4,
        "the tool printed 'fence' for all four, including pause"
    );
    assert_eq!(
        d.pause_printed_as_fence().len(),
        1,
        "the mislabel must be measured from the output, not assumed from the tool name"
    );

    // Attribution by section, which is the distinction the retired generator got wrong.
    let excl = ".text._RNvMNtCs1_4crateNtB2_4Gate21try_acquire_exclusive";
    let owner = ".text._RNvMNtCs1_4crateNtB5_5Owner3new";
    assert_eq!(
        d.in_section(excl, FenceKind::RwRw).len(),
        1,
        "the SeqCst fence belongs to the first body"
    );
    assert_eq!(
        d.in_section(owner, FenceKind::RwW).len(),
        1,
        "the release fence belongs to the second body"
    );
    assert_eq!(d.section_fence_count(owner), 1);
    assert_eq!(
        d.count_kind(FenceKind::RwRw),
        1,
        "and none of the second body's fences is a SeqCst fence"
    );
    // A section with no fences is still announced, so an absent-function claim can be told from a zero-count one.
    assert!(
        d.sections_matching("nothing_here").is_empty(),
        "a fragment that matches no section finds none"
    );
    assert_eq!(
        d.sections_matching("Owner3new").len(),
        1,
        "a fragment must find the announced section"
    );

    // Accounting must close on a small input as well as a large one.
    assert_eq!(
        d.accounting_gaps(),
        Vec::<String>::new(),
        "the fixture's census must account for itself:\n{}",
        d.describe()
    );
    assert!(!d.is_vacuous());
}

/// Sections and labels must reset at a member boundary, otherwise a fence in object B is reported as living in the
/// last section named by object A.
#[test]
fn disasm_attribution_resets_at_a_member_boundary_sam() {
    let text = "lib.rlib(a.o):\tfile format elf64-littleriscv\n\
                \n\
                Disassembly of section .text.first_function:\n\
                \n\
                0000000000000000 <first_function>:\n       \
                0: 0330000f     \tfence\trw, rw\n\
                \n\
                lib.rlib(b.o):\tfile format elf64-littleriscv\n\
                \n\
                Disassembly of section .text.second_function:\n\
                \n\
                0000000000000000 <second_function>:\n       \
                0: 0230000f     \tfence\tr, rw\n";
    let d = scan_recorded(text, None).expect("two-member output must parse");
    assert_eq!(d.members.len(), 2, "both members must be seen");
    let first = d
        .fences
        .iter()
        .find(|f| f.decoded == FenceKind::RwRw)
        .expect("the SeqCst fence");
    let second = d
        .fences
        .iter()
        .find(|f| f.decoded == FenceKind::RRw)
        .expect("the acquire fence");
    assert_eq!(first.member, "a.o");
    assert_eq!(
        second.member, "b.o",
        "a fence after a new banner must be attributed to the new member"
    );
    assert_eq!(second.section, ".text.second_function");
    assert_eq!(first.label, "first_function");
    assert_eq!(
        second.label, "second_function",
        "labels must not leak across a member boundary"
    );
    assert_eq!(d.accounting_gaps(), Vec::<String>::new());
}

/// A census built from nothing must be refused. Empty output, output with no member banner, and output whose
/// instruction lines the grammar cannot read are three different failures and each needs its own message, because
/// "found no fences" and "could not read the file" lead to different fixes.
#[test]
fn disasm_fails_loudly_on_unusable_input_sam() {
    let tool = Tool {
        program: "fake-objdump".into(),
        path: std::path::PathBuf::from("/nonexistent/fake-objdump"),
        version: "used only to name the census".into(),
        dependency: "synthetic input for a parser test".into(),
    };
    let p = std::path::Path::new("synthetic");

    let e = disasm::analyse("", &tool, p).expect_err("empty output cannot be a census");
    assert!(
        e.contains("no member banner"),
        "empty input must be named as such: {e}"
    );

    let e = disasm::analyse("just prose\nand more prose\n", &tool, p)
        .expect_err("output with no instruction lines cannot be a census");
    assert!(
        e.contains("no member banner"),
        "a banner-free stream must be refused: {e}"
    );

    // A banner but unreadable instruction lines: the grammar does not match this tool's shape, which is a different
    // problem from having no fences.
    let weird = "lib.rlib(a.o):\tfile format elf64-littleriscv\nDisassembly of section .text.foo:\n\
                 0000000000000000 <foo>:\n     0: nonsense not-an-encoding fence rw, rw\n";
    let e = disasm::analyse(weird, &tool, p)
        .expect_err("an unparsable instruction column must not pass");
    assert!(
        e.contains("not one parsed instruction"),
        "a grammar mismatch must be reported as a grammar mismatch: {e}"
    );

    // And a census that found instructions but no fences is empty in the way that matters for the counts: reported
    // by is_vacuous rather than accepted as a clean zero.
    let nofence = "lib.rlib(a.o):\tfile format elf64-littleriscv\nDisassembly of section .text.foo:\n\
                   0000000000000000 <foo>:\n     0: 00a588b3     \tadd\ta7, a1, a0\n";
    let d = disasm::analyse(nofence, &tool, p).expect("one instruction line is a parseable census");
    assert!(
        d.is_vacuous(),
        "a census with no FENCE words proves nothing about fences: {d:?}"
    );
    assert_eq!(d.instructions, 1, "the denominator must still be counted");
}

/// The two disassemblers announce members differently, and the same census must come out of both.
///
/// `llvm-objdump` writes `path/to/lib.rlib(member.o):` while GNU `objdump` writes `member.o:` under an `In archive
/// <path>:` line. A grammar that read only the parenthesised form would attribute every GNU fence to an empty member
/// name and merge the counts of two objects, which is a wrong number that still looks like a passing gate.
#[test]
fn disasm_handles_both_banner_spellings_sam() {
    // Both fixtures describe the same two instructions in one object, differing only in the banner style.
    let llvm = "x.rlib(a.o):\tfile format elf64-littleriscv\n\
                Disassembly of section .text.foo:\n\
                0000000000000000 <foo>:\n       0: 0330000f     \tfence\trw, rw\n";
    let gnu = "In archive x.rlib:\n\
               a.o:     file format elf64-littleriscv\n\
               Disassembly of section .text.foo:\n\
               0000000000000000 <foo>:\n   0:\t0330000f         \tfence\trw,rw\n";
    for (name, text) in [("llvm", llvm), ("gnu", gnu)] {
        let d =
            scan_recorded(text, None).unwrap_or_else(|e| panic!("{name} banner must parse: {e}"));
        assert_eq!(
            d.members,
            vec!["a.o".to_string()],
            "{name}: the member name must be recovered"
        );
        assert_eq!(d.count_kind(FenceKind::RwRw), 1, "{name}: one SeqCst fence");
        assert_eq!(d.instructions, 1, "{name}: one instruction line");
        assert_eq!(d.accounting_gaps(), Vec::<String>::new(), "{name}: {d:?}");
    }
    // GNU prints the pause word as `pause` and omits operands; the census must still classify it by encoding.
    let gnu_pause = "In archive x.rlib:\na.o:     file format elf64-littleriscv\n\
                     Disassembly of section .text.foo:\n0000000000000000 <foo>:\n   0:\t0100000f        \tpause\n";
    let d = scan_recorded(gnu_pause, None).expect("a pause line must parse");
    assert_eq!(
        d.count_kind(FenceKind::Pause),
        1,
        "pause must be classified from its word"
    );
    assert_eq!(
        d.ordering().count(),
        0,
        "and excluded from the ordering census"
    );
    assert_eq!(
        d.printed_fence_total(),
        0,
        "GNU names it pause, so a mnemonic census would report no fence at all here"
    );
    assert_eq!(
        d.disagreements().len(),
        0,
        "both spellings are legitimate renderings, not disagreements"
    );
}

// ------------------------------------------------------- the live census

/// The census, and the dependency it rests on.
///
/// Counts are printed rather than asserted, with two exceptions that are claims about the source rather than about
/// inlining. The retiredbenerator's own header warns that these numbers move with the build, and a gate pinned to
/// one build's totals fails on a toolchain update while telling the reader nothing about the code.
///
/// # The emitted SeqCst total is not one of those exceptions
///
/// This test used to assert `count_kind(RwRw) == 3` and to describe that 3 as the source-level fence count. It is
/// not: it is the number of *machine bodies* the linker ended up with after inlining, which is a property of the
/// build. The crate declares exactly two `fence(Ordering::SeqCst)` expressions, `gate.rs:303` and `gate.rs:440`, so
/// the old assertion was already one inlining decision away from the source even when it passed. U7a is what
/// proved it: adding `Arena::boot`, `Arena::allocate` and `Arena::release_spare`, which each take the gate, moved
/// the count to 6 with no change whatever in the fence code, because `Gate::acquire`'s barrier now also emits into
/// three arena sections. The claim that survives that is the one below, which separates the two things:
///
/// * the source expression count, read from the crate's own text and independent of any build; and
/// * provenance of every emitted copy, i.e. each `rw,rw` must live in a `gate` or `arena` section, bounded per
///   section by the source site count, so an unexpected copy outside those modules fails outright and an excess
///   inside one is only possible up to the number of barriers the source declares.
///
/// The emitted total is printed. A toolchain update that changes inlining changes the printed number and nothing
/// else; a new hand-written SeqCst fence, or one appearing somewhere it should not, fails.
#[test]
fn disasm_fence_census_gate_sam() {
    let d = live();
    assert!(
        !d.is_vacuous(),
        "the disassembly census found nothing, so it proves nothing:\n{}",
        d.describe()
    );
    assert_eq!(
        d.accounting_gaps(),
        Vec::<String>::new(),
        "the census does not account for itself:\n{}",
        d.describe()
    );

    // The source-level claim, read from the source rather than inferred from a build.
    let sites = seqcst_source_sites();
    assert_eq!(
        sites.len(),
        2,
        "the crate is expected to declare exactly two fence(Ordering::SeqCst) expressions in production code \
         (owner_barrier and the borrower's fall-through arm). Change this number deliberately, as a change to the \
         gate's barrier design. Found: {sites:?}"
    );

    // The emitted total is a consequence of the above plus inlining, so it is reported, not pinned.
    let seqcst = d.count_kind(FenceKind::RwRw);
    println!(
        "source SeqCst sites = {}; emitted rw,rw fences = {seqcst}",
        sites.len()
    );
    assert!(
        seqcst >= sites.len(),
        "fewer emitted fences than source expressions means the census is not reading every member: {seqcst} vs {}",
        sites.len()
    );

    // Every emitted copy must be traceable to a gated function. This is the part that
    // catches a real change: an unexpected SeqCst fence outside gate/arena fails here no matter how the build
    // inlines. The per-section bound below is deliberately NOT one copy.
    //
    // It used to be, on the reading that two copies in one section "would mean a barrier duplicated within a
    // single function". Measured, that reading is false: a compiler may duplicate one barrier expression within a
    // single body, and `Owner::new`'s barrier sits inside a `loop`, which is precisely where that happens. The
    // section for `Gate::acquire` on rustc 1.103 shows the triple `fence rw,w` / `fence rw,rw` / `fence r,rw` at
    // 0x38 and again, byte-identical, at 0x60 - the same statement, loop-peeled. Nothing about the barrier changed;
    // the toolchain reorganised the code around it. So the surviving claim is the count of *distinct* barriers a
    // body can hold, bounded by what the source actually declares.
    let mut owners: Vec<&str> = d
        .fences
        .iter()
        .filter(|f| f.decoded == FenceKind::RwRw)
        .map(|f| f.section.as_str())
        .collect();
    owners.sort_unstable();
    owners.dedup();
    for s in &owners {
        assert!(
            carries_gate_section(s),
            "a fence rw,rw was emitted into {s}, which is neither a gate body nor a gated arena entry point; \
             either a SeqCst fence appeared outside the gate, or attribution needs re-reading"
        );
        // Peel-safe bound, per copy rather than per section. The source pairs each barrier with an acquire load
        // immediately after it (`owner_barrier` then the load of `requested`), so every emitted copy must still have
        // an `fence r,rw` after it in its own section. Duplicating a statement duplicates the pair, so this holds
        // however the loop is unrolled; a barrier with nothing ordered after it is not a gate barrier.
        let barriers = d.in_section(s, FenceKind::RwRw);
        for b in &barriers {
            assert!(
                d.fences
                    .iter()
                    .any(|f| f.section == *s && f.decoded == FenceKind::RRw && f.addr > b.addr),
                "section {s} has a fence rw,rw at 0x{:x} with no acquire fence after it; the gate emits each \
                 barrier immediately before a load, so this copy orders nothing",
                b.addr
            );
        }
    }
    println!(
        "rw,rw fence sections ({}): {}",
        owners.len(),
        owners.join(", ")
    );

    // Each gate accessor has its own body, which is the claim the retired generator made from labels and got wrong.
    for frag in GATE_SECTIONS {
        let secs = d.sections_matching(frag);
        assert_eq!(
            secs.len(),
            1,
            "expected exactly one section named for {frag}, got {secs:?}"
        );
        let hits = d.in_section(secs[0], FenceKind::RwRw);
        // At least one, not exactly one. The accessor having its own body is the claim here; how many machine
        // copies of the barrier that body holds is an inlining decision, and the loop above already bounds it by
        // requiring every copy to be followed by its acquire load.
        assert!(
            !hits.is_empty(),
            "section {} holds no fence rw,rw at all\n{}",
            secs[0],
            d.describe()
        );
        println!("{frag}: {} emitted barrier copy(s)", hits.len());
    }

    // No TSO fence anywhere in the crate. The published single occurrence came from a misread encoding, not from
    // the binary: a compare-and-swap carries its ordering in the LR/SC bits.
    assert_eq!(
        d.count_kind(FenceKind::Tso),
        0,
        "a fence.tso appeared, which means either an AcqRel fence was added or the decoder is wrong about fm=8\n{}",
        d.describe()
    );

    // Every other number is reported, not pinned.
    println!(
        "disassembly census (external dependency, not hermetic):\n{}\n\
         ordering fences = {}, pause words excluded = {}, unpinned encodings = {}",
        d.describe(),
        d.ordering().count(),
        d.count_kind(FenceKind::Pause),
        d.count_kind(FenceKind::Other),
    );
}

/// The pause exclusion must be a measured property of this build, not folklore about the tool.
///
/// `spin_loop` is used in three spin sites in this crate, so a release build emits the hint. If the count ever
/// reaches zero the census stops needing the exclusion, and that has to be visible rather than assumed.
#[test]
fn disasm_pause_words_are_present_and_excluded_sam() {
    let d = live();
    let pause = d.count_kind(FenceKind::Pause);
    assert!(
        pause > 0,
        "no pause word in the release build, so the spin loops were removed or this target changed; the exclusion \
         rule in the encoding document needs revisiting\n{}",
        d.describe()
    );
    // Every pause word must be decoded from its encoding, and none may sit in the ordering census.
    for f in d.fences.iter().filter(|f| f.decoded == FenceKind::Pause) {
        assert_eq!(
            f.word, 0x0100_000f,
            "a pause fence must carry the documented word, got {:#010x}",
            f.word
        );
        assert_eq!(
            f.fields.succ, 0,
            "an empty successor set is what makes this not an ordering operation"
        );
        assert!(!f.decoded.is_ordering());
    }
    // The gap between a mnemonic census and an encoding census has to be expressed in a way that holds for either
    // tool, because the two spell the hint differently. What is invariant is that every ordering fence prints with a
    // `fence` mnemonic, so any excess over the ordering total is exactly the pause words the tool chose to call
    // fences. Under llvm-objdump that excess is the whole pause count; under GNU objdump it is zero.
    let printed = d.printed_fence_total();
    let ordering = d.ordering().count();
    let as_fence = d.pause_printed_as_fence().len();
    assert!(
        printed >= ordering,
        "the tool printed fewer fence mnemonics ({printed}) than there are ordering fences ({ordering}), so some \n         ordering instruction carries an unexpected mnemonic:\n{}",
        d.describe()
    );
    assert_eq!(
        printed - ordering,
        as_fence,
        "the excess of printed fences over ordering fences must equal the pause words spelled as fences:\n{}",
        d.describe()
    );
    assert_eq!(
        ordering + d.count_kind(FenceKind::Pause),
        d.fences.len(),
        "ordering fences plus pause words must be the whole FENCE-opcode population:\n{}",
        d.describe()
    );
    println!(
        "pause words = {}, printed-fence total = {printed}, ordering fences = {ordering}, spelled-as-fence = {as_fence}",
        d.count_kind(FenceKind::Pause)
    );
}

/// The label-versus-section divergence the retired generator recorded and then misinterpreted.
///
/// Its output named `Owner3new` as one of the three fence-holding functions. That is objdump's nearest-preceding
/// label, not a location: in the build measured here, no `.text` section carries that name, because the function has
/// no body of its own and its `spin_loop` sits inside a caller. Asserting the divergence rather than the old
/// conclusion keeps the correction pinned: if the labelling ever stops disagreeing, the reason needs re-reading.
#[test]
fn disasm_section_names_and_symbol_labels_can_disagree_sam() {
    let d = live();
    // One section per emitted copy, which is what the divergence is about. The set is not pinned to size: it is
    // `{gate bodies} + {functions the inliner copied the barrier into}`, so it grows when a unit adds a gated entry
    // point and says nothing about correctness when it does. What must hold is that the gate's own three bodies are
    // present, and that nothing outside the gate/arena modules joined them.
    let mut secs: Vec<&str> = d
        .fences
        .iter()
        .filter(|f| f.decoded == FenceKind::RwRw)
        .map(|f| f.section.as_str())
        .collect();
    secs.sort_unstable();
    secs.dedup();
    assert!(
        secs.iter().all(|s| carries_gate_section(s)),
        "an rw,rw fence sits outside gate/arena: {secs:?}"
    );
    for frag in GATE_SECTIONS {
        assert!(
            secs.iter().any(|s| s.contains(frag)),
            "no rw,rw fence is attributed to a section for {frag}: {secs:?}"
        );
    }
    // And the labels objdump printed for those same fences need not match, because a label is only the nearest
    // preceding symbol.
    let labels: Vec<&str> = d
        .fences
        .iter()
        .filter(|f| f.decoded == FenceKind::RwRw)
        .map(|f| f.label.as_str())
        .collect();
    let label_sections_agree = labels
        .iter()
        .zip(secs.iter())
        .all(|(l, s)| s.contains(l.rsplit('_').next().unwrap_or("")));
    println!(
        "rw,rw fences: sections {secs:?}; labels {labels:?}; label/section agreement = {label_sections_agree}"
    );
    // The divergence, asserted against the checked-in artefact rather than against whichever build is live. In that
    // record the label list names `Owner3new` as a fence-holding function while the section list names
    // `Gate7acquire` for the same barrier: a label is only objdump's nearest preceding symbol, so it can attribute a
    // body to a function that has no code of its own. Which way a given build falls is an inlining decision and
    // moved between rustc 1.102 and 1.103 (Owner::new has its own section now), so the engine attributes by section
    // name and this test pins the reason why.
    let art =
        std::fs::read_to_string(recorded_artifact()).expect("recorded artefact must be readable");
    // Take the symbol entries, not the commentary: the note under the label list names the section it disagrees
    // with, so a substring test over the whole block would find both names in both blocks.
    let block_lines = |head: &str| -> Vec<String> {
        art.split("## ")
            .find(|b| b.starts_with(head))
            .unwrap_or("")
            .lines()
            .filter(|l| l.starts_with("  .text.") || (l.starts_with("  _RNv") && l.contains('@')))
            .map(|l| l.trim().to_string())
            .collect()
    };
    let label_lines = block_lines("which functions hold");
    let section_lines = block_lines("the ELF sections holding");
    let has = |v: &[String], frag: &str| v.iter().any(|l| l.contains(frag));
    assert!(
        !label_lines.is_empty() && !section_lines.is_empty(),
        "neither list could be read from the artefact: labels {label_lines:?} sections {section_lines:?}"
    );
    assert!(
        has(&label_lines, "Owner3new") && !has(&section_lines, "Owner3new"),
        "the artefact is the proof that labels and sections disagree for the same barrier: labels had \
         {label_lines:?} vs sections {section_lines:?}"
    );
    assert!(
        has(&section_lines, "Gate7acquire") && !has(&label_lines, "Gate7acquire"),
        "and in the other direction too: sections name Gate7acquire where the label list does not: \
         {section_lines:?} vs {label_lines:?}"
    );
    let owner = d.sections_matching("Owner3new");
    println!(
        "live sections named for Owner3new: {owner:?} (recorded build had none; label/section divergence is the \
         invariant, not which side any build lands on)"
    );
    for s in &owner {
        assert!(
            carries_gate_section(s),
            "live Owner3new section {s} is outside gate/arena"
        );
    }
}

/// Compare against the recorded artefact for the same kind of claim, without comparing counts.
///
/// `docs-sam/data/gate-strength-rlib-dis-sam.txt` names the rlib it came from in its header, and that rlib is not
/// the one this build produces. Its fence totals were 29/28/3 against the 39/50/3 measured here, nearly a factor of
/// two apart in the acquire and release counts while the SeqCst count held. So this test checks the shape of the
/// claims, which are what both builds share. It does not treat the recorded numbers as an oracle: doing so is how a
/// build difference gets written up as a regression.
///
/// That last sentence was written while the SeqCst count still agreed, and the assertion below had quietly made an
/// exception to the rule it states: it required the live build to reproduce the recorded 3. U7a broke that, because
/// three new gated entry points caused the barrier to inline into three more bodies, so the live build reports 6
/// against a record that is correct for its own build. The comparison is now the one the doc describes: the live
/// build must not have *fewer* SeqCst fences than the record, which would mean a barrier disappeared, and every
/// live fence must be attributable to the gate or to a gated arena entry point. The recorded 3 stays pinned, since
/// that is a fact about a checked-in file.
#[test]
fn disasm_recorded_artifact_agrees_on_claims_not_counts_sam() {
    let art = recorded_artifact();
    let text = std::fs::read_to_string(&art)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", art.display()));

    // The header must name the source rlib, which is what makes a count comparison meaningful or not.
    let src_line = text
        .lines()
        .find(|l| l.starts_with("# Source rlib:"))
        .expect("the generated artefact records the rlib it came from");
    // `# Source rlib: <name>.rlib (<bytes> bytes)`, so the artefact name is the fourth field.
    let recorded = src_line
        .split_whitespace()
        .nth(3)
        .and_then(|w| w.strip_suffix(".rlib"))
        .unwrap_or("")
        .to_string();
    assert!(
        !recorded.is_empty(),
        "the source rlib line names no artefact: {src_line}"
    );

    // The census rows, read by their shape: a count, then the word `fence`, then the form. Header comments and
    // disassembly bodies are skipped: a `# fence.tso count (0 expected...)` line states intent rather than a
    // measurement, and a body line such as `14: 0100000f fence w, 0` starts with an address, not a count.
    let mut rows: Vec<(usize, String)> = Vec::new();
    for l in text.lines() {
        let mut it = l.split_whitespace();
        let (Some(n), Some(mnemonic)) = (it.next(), it.next()) else {
            continue;
        };
        if mnemonic != "fence" {
            continue;
        }
        let Ok(n) = n.parse::<usize>() else { continue };
        let form = format!("fence {}", it.collect::<Vec<_>>().join(" "));
        assert!(
            form.trim_end() != "fence",
            "a census row names a count but no fence form: {l:?}"
        );
        rows.push((n, form));
    }
    // Whitespace-insensitive so `fence rw, rw` and a hypothetical `fence rw,rw` both match the same form.
    let find = |want: &str| -> usize {
        rows.iter()
            .filter(|(_, f)| f.replace(' ', "") == want)
            .map(|(n, _)| *n)
            .sum()
    };
    let seqcst = find("fencerw,rw");
    // Pinned, because this is a fact about a checked-in file rather than about a build: the artefact records the
    // pre-U7a rlib named in its own header, where three bodies held the barrier. Regenerating it from a later build
    // is a deliberate act, and this line is what forces someone to notice that the record changed.
    assert_eq!(
        seqcst, 3,
        "the recorded artefact pre-dates U7a and must report the three sites it measured: {rows:?}"
    );
    // The artefact's TSO count is written as a comment, so no census row may carry a tso form at all.
    assert!(
        find("fence.tso") == 0,
        "the recorded artefact must report no fence.tso: {rows:?}"
    );
    assert!(
        text.contains("fence.tso count (0 expected"),
        "the recorded artefact states the zero-TSO expectation explicitly"
    );

    // The live build must agree on the claims, even where totals differ.
    //
    // The claim both builds share is shape, not arithmetic: the artefact's own census is a one-section-per-copy
    // record of the gate's barrier, and so is this build's. Equality of the two totals was asserted here, and that
    // is exactly the comparison this test's doc says not to make, since the artefact came from a different
    // compilation. U7a is what turned the contradiction into a failure: the artefact still reports 3 and the live
    // build reports 6, both correct for their own build.
    let d = live();
    assert!(
        d.count_kind(FenceKind::RwRw) >= seqcst,
        "the live build lost SeqCst sites the artefact had: {seqcst} vs {}",
        d.count_kind(FenceKind::RwRw)
    );
    assert!(
        d.fences
            .iter()
            .filter(|f| f.decoded == FenceKind::RwRw)
            .all(|f| carries_gate_section(&f.section)),
        "the live build's rw,rw fences are not all attributed to gate/arena sections"
    );
    assert_eq!(
        d.count_kind(FenceKind::Tso),
        0,
        "neither build may carry a fence.tso"
    );

    // The artefact's exclusion rule, stated in its own comment, is the rule this engine implements.
    assert!(
        text.contains("it is NOT a fence"),
        "the recorded artefact states the pause exclusion rule; the engine must implement what the artefact says"
    );
    // The artefact's label-versus-section correction, asserted as a fact about the checked-in file rather than as a
    // requirement on the live build. In the recorded build the symbol label `Owner3new` appeared among the
    // fence-holding functions while its section count line reads 0, i.e. the body was attributed by label to a
    // function that had no code of its own. That is the correction this engine enforces by reading section names.
    //
    // It used to also demand `live().sections_matching("Owner3new").is_empty()`, which asked a 1.103 build to agree
    // with a 1.102 build about inlining. Measured, it no longer does: Owner::new now has its own section. The
    // divergence is real either way, only its direction moved, so pinning one build's answer was the wrong test.
    let recorded_owner_sections = text
        .lines()
        .find(|l| l.contains("ELF sections whose name contains Owner3new"))
        .unwrap_or("");
    assert!(
        recorded_owner_sections.contains("): 0"),
        "the artefact must record that Owner::new had no section of its own in the build it came from; \
         if the artefact was regenerated, this line and the note above it need re-reading together: \
         {recorded_owner_sections:?}"
    );
    assert!(
        text.contains("not section names"),
        "the artefact notes that its function list came from symbol labels rather than sections"
    );
    // And the live build's own invariant, independent of which functions the inliner gave bodies to: every section
    // that carries a barrier is a gate or gated-arena section.
    let live_owner = d.sections_matching("Owner3new");
    for s in &live_owner {
        assert!(
            carries_gate_section(s),
            "live Owner3new section {s} is outside gate/arena"
        );
    }
    println!(
        "live Owner3new sections = {} (the recorded build had 0; label/section divergence moved with the toolchain)",
        live_owner.len()
    );
    println!(
        "recorded artefact came from {recorded}.rlib; recorded SeqCst {seqcst} vs live {}; the raw totals are not \
         equal because the artefact pre-dates U7a's gated arena entry points, and both are correct for their own \
         build\n      recorded totals {rows:?}",
        d.count_kind(FenceKind::RwRw)
    );
}

/// The dependency itself, asserted rather than assumed. A gate that reads a tool's output has to say which tool, and
/// has to fail with an actionable message when it is not there.
#[test]
fn disasm_reports_its_external_dependency_sam() {
    if std::env::var_os("FIBMALLOC_DISASM_TEXT").is_some() {
        // In supplied-text mode there is no tool to interrogate, and asserting one exists would be wrong. The
        // hermeticity claim is still checked above by the parser tests via scan_recorded.
        println!("skipped tool discovery: FIBMALLOC_DISASM_TEXT is set");
        return;
    }
    let t = Tool::find().expect(
        "no disassembler found. This gate depends on external binary tooling (llvm-objdump or objdump) and is not \
         hermetic; install one or set FIBMALLOC_OBJDUMP.",
    );
    assert!(
        !t.version.is_empty(),
        "{} reported no version string",
        t.program
    );
    assert!(
        t.path.is_file(),
        "{} resolved to a path that is not a file: {}",
        t.program,
        t.path.display()
    );
    assert!(
        t.dependency.contains("not hermetic"),
        "the tool must carry a dependency statement saying the gate is not hermetic: {}",
        t.dependency
    );
    let d = live();
    let desc = d.describe();
    assert!(
        desc.contains("external dependency"),
        "a census must name the external tool it relied on:\n{desc}"
    );
    assert!(
        desc.contains("not hermetic"),
        "the report must state that it is not hermetic:\n{desc}"
    );
    assert!(
        desc.contains("version"),
        "the tool's version must be recorded:\n{desc}"
    );
    // The named tool must be the one that actually ran, including where it was found. Supplied-text mode returns
    // above, so a census here always came from a real invocation.
    assert_eq!(
        d.tool, t.program,
        "the report must name the tool that produced the census:\n{desc}"
    );
    assert_eq!(
        d.tool_path,
        t.path.display().to_string(),
        "and where it was found:\n{desc}"
    );
    // A bogus override must be refused rather than falling back to another tool, because silently choosing a
    // different binary would make the recorded version line a lie. Tested through the override entry point rather
    // than by setting the environment, since these tests run concurrently in one process.
    let e = Tool::from_override(Some(std::ffi::OsStr::new("/nonexistent/fake-objdump-sam")))
        .expect_err("a missing override path must not fall back to another tool");
    assert!(
        e.contains("not a file"),
        "the override failure must name the bad path: {e}"
    );
    // And a real override must be honoured, so the gate works on a machine where the tool lives elsewhere.
    let over =
        Tool::from_override(Some(t.path.as_os_str())).expect("a valid override must be accepted");
    assert_eq!(
        over.path, t.path,
        "the override must select the named binary"
    );
    println!(
        "disassembly dependency: {} at {}, {}",
        t.program,
        t.path.display(),
        t.version
    );
}

/// The retired generator's `--section` approach, and why this engine does not use it.
///
/// Measured, not remembered: asking for one section of a multi-member archive makes `llvm-objdump` warn that the
/// section exists in no input file, because section names are per member while the option applies per file. The
/// retired script worked around that by extracting members to disk first. If a future LLVM fixes this, the warning
/// becomes an empty result, and an engine that trusted the option would report zero fences instead of an error.
/// Asserted so a change in behaviour is noticed rather than absorbed.
#[test]
fn disasm_archive_section_selection_is_not_reliable_sam() {
    // This check is about how a real tool handles an option, so supplied-text mode cannot answer it. Declining here
    // is not a silent skip: the mode was chosen deliberately by the caller, and the message says what was not run.
    if std::env::var_os("FIBMALLOC_DISASM_TEXT").is_some() {
        println!(
            "skipped: FIBMALLOC_DISASM_TEXT is set, so no binary was invoked to test its option handling"
        );
        return;
    }
    let t = Tool::find().expect("a disassembler is required for this check");
    let p = artifact();
    // Ask for a section that demonstrably exists, taken from the tool's own listing rather than a hard-coded
    // mangle, because the mangled prefix carries a hash that changes with the toolchain.
    let secs = d_sections(&t, &p);
    let Some(target) = secs.first() else {
        panic!(
            "objdump reported no .text sections for {}, so there is nothing to ask it to select",
            p.display()
        );
    };
    let out = std::process::Command::new(&t.path)
        .arg("-d")
        .arg(format!("--section={target}"))
        .arg(&p)
        .output()
        .expect("the tool must be runnable");
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let selected = stdout.contains("Disassembly of section");
    println!(
        "section selection over an archive: asking for {target}, exit {}, got_sections={selected}, stderr: {}",
        out.status,
        stderr.trim()
    );
    // Either outcome is acceptable going forward, but it must be one of these two and not a silent partial read:
    // the option still cannot see per-member sections, or it now works and this engine's single-invocation approach
    // could be simplified.
    if !selected {
        assert!(
            !stderr.trim().is_empty() || !out.status.success(),
            "the tool returned no sections and no explanation, so the census could not have detected the failure"
        );
    }
}

/// The section names objdump reports for the artefact, taken from a direct invocation rather than from the engine,
/// because this test is about the tool's option handling and must not depend on the census succeeding.
fn d_sections(t: &Tool, p: &std::path::Path) -> Vec<String> {
    let out = std::process::Command::new(&t.path)
        .arg("-d")
        .arg(p)
        .output()
        .expect("the tool must be runnable");
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut out = Vec::new();
    for l in text.lines() {
        // A let-chain, so the section filter and the rule match stay in one condition instead of nested ifs.
        if let Line::Section { name } = line(l)
            && name.starts_with(".text.")
        {
            out.push(name.to_string());
        }
    }
    out
}

/// The grammar must cover the tool's real output, not merely some of it.
///
/// Measured on the release build: 9,698 lines of llvm-objdump output split into 8,716 instruction lines, 375 labels,
/// 112 section banners, 4 member banners, and 491 blank separators, which is every line. Any non-blank line left
/// unmatched would mean a rule gap, and a rule gap in a census is a silently low count rather than an error. GNU
/// objdump adds exactly one such line, its `In archive <path>:` prelude, which names the file rather than a member.
#[test]
fn disasm_grammar_covers_all_real_output_sam() {
    let d = live();
    let classified: usize = d.by_line_kind.values().sum();
    assert_eq!(
        classified,
        d.source_lines,
        "the per-rule tally must equal the input length:\n{}",
        d.describe()
    );
    let nonblank: usize = d.by_line_kind["instr"]
        + d.by_line_kind["label"]
        + d.by_line_kind["section"]
        + d.by_line_kind["member"];
    assert!(
        nonblank > 5000,
        "a real release rlib yields thousands of classified lines, got {nonblank}"
    );
    // Blank lines are `other` by definition; anything else in `other` must be the one known prelude line.
    assert!(
        d.unparsed.is_empty(),
        "substantive output must match a rule, but these lines did not: {:?}",
        d.unparsed
    );
    println!(
        "grammar coverage: {classified} of {} lines classified, {nonblank} substantive, {} unmatched non-blank",
        d.source_lines,
        d.unparsed.len()
    );
}

// ------------------------------------------------------- shared setup

/// The live census, resolved once per test so each assertion stands alone and can be filtered by name.
fn live() -> Dis {
    match scan_recorded_or_live() {
        Ok(d) => d,
        Err(e) => panic!("disassembly gate: {e}"),
    }
}

/// Prefer `FIBMALLOC_DISASM_TEXT`, which lets the gate run over captured output on a machine without a
/// disassembler. That is a deliberate escape hatch, not a silent fallback: when it is used, the report says the
/// output was supplied rather than produced, and every count assertion below still runs against real tool output.
fn scan_recorded_or_live() -> Result<Dis, String> {
    if let Some(v) = std::env::var_os("FIBMALLOC_DISASM_TEXT") {
        let text = std::fs::read_to_string(&v).map_err(|e| {
            format!(
                "FIBMALLOC_DISASM_TEXT names {}, which cannot be read: {e}",
                v.display()
            )
        })?;
        return disasm::scan_recorded(&text, None);
    }
    disasm::scan(None)
}

/// Which crate sources declare the barrier, excluding test modules.
///
/// Read from the tree rather than from the binary, because the point being asserted is a design property of the
/// gate: two hand-written `fence(Ordering::SeqCst)` expressions, the owner's barrier and the borrower's
/// fall-through. Production code is the region before each file's first column-0 `#[cfg(test)]`, which is the
/// convention every module in `fibmalloc-core/src` follows, and `*_test.rs` files are separate modules declared
/// under `cfg(test)` in `lib.rs`, so they are skipped by name.
fn seqcst_source_sites() -> Vec<String> {
    let root = fibmalloc_sam_tools::repo::root().expect("repository not found: set FIBMALLOC_REPO");
    let src = root.join("fibmalloc-core/src");
    let mut out = Vec::new();
    let mut files: Vec<_> = std::fs::read_dir(&src)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", src.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension().and_then(|x| x.to_str()) == Some("rs")
                && !p.to_string_lossy().contains("_test.rs")
        })
        .collect();
    files.sort();
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        for (i, l) in text.lines().enumerate() {
            // Column-0 `#[cfg(test)]` opens a module that the shipped crate does not build.
            if l.starts_with("#[cfg(test)]") {
                break;
            }
            // Prose about the barrier quotes the same spelling, so only code counts. gate.rs:286 is such a line.
            // `//` also covers `///` and `//!`, and no production source in this crate uses a `/* */` block
            // comment, which is why no multi-line-comment state machine is needed here.
            let t = l.trim_start();
            if t.starts_with("//") || t.contains("/*") {
                continue;
            }
            // Matched as two substrings rather than one literal path, so the count does not depend on how the
            // call is spelled: the crate currently writes `core::sync::atomic::fence(Ordering::SeqCst)` with the
            // path inline, and an added `use ...atomic::fence` would make the same call `fence(Ordering::SeqCst)`.
            if l.contains("fence(") && l.contains("Ordering::SeqCst") {
                out.push(format!(
                    "{}:{}",
                    f.file_name().unwrap().to_string_lossy(),
                    i + 1
                ));
            }
        }
    }
    out
}

/// Is this section a body that legitimately holds a copy of the gate's barrier?
///
/// `gate` for the accessors themselves, `arena` for the gated entry points the inliner copies `Gate::acquire`
/// into. The anchor is the module segment that follows the crate name in the mangled section, so it matches
/// `14fibmalloc_core4gate` / `14fibmalloc_core5arena` and not an incidental `5arena` further along the name, which
/// is what a bare substring test would accept: `4runsNtB6_13StackMagazine5evictNCNvMs4_NtB8_5arena...` names a runs
/// function that merely mentions an arena type in its signature.
fn carries_gate_section(section: &str) -> bool {
    section.contains("14fibmalloc_core4gate") || section.contains("14fibmalloc_core5arena")
}

/// The artefact the census reads, named so a verdict can be traced to a build.
fn artifact() -> std::path::PathBuf {
    disasm::rlib(None).unwrap_or_else(|e| panic!("disassembly gate: {e}"))
}

/// Where the retired generator's recorded output lives.
///
/// The artefact is checked into the library, so it resolves through the shared repository root rather than a
/// relative guess: the tooling crate is a sibling of the library, so `..` from here is the workspace, which has
/// no `docs-sam` of its own.
fn recorded_artifact() -> std::path::PathBuf {
    let root = fibmalloc_sam_tools::repo::root()
        .unwrap_or_else(|| std::env::current_dir().expect("working directory"));
    let cand = root.join("docs-sam/data/gate-strength-rlib-dis-sam.txt");
    assert!(
        cand.is_file(),
        "no recorded disassembly artefact found at {cand:?}"
    );
    cand
}
