use dcuo_companion::{memory, process};
use std::io::{self, Read};
fn search_name(pid: i32, batches: usize) -> Result<(), Box<dyn std::error::Error>> {
    if !(1..=128).contains(&batches) {
        return Err("batches must be 1 to 128".into());
    }
    let mut input = String::new();
    io::stdin()
        .take(259)
        .read_to_string(&mut input)
        .map_err(|_| "stdin must be bounded UTF8")?;
    if input.len() > 258 {
        return Err("stdin reference exceeds bound".into());
    }
    let name = input.strip_suffix('\n').unwrap_or(&input);
    let name = name.strip_suffix('\r').unwrap_or(name);
    let mut search = dcuo_companion::discovery::NameSearch::new(pid, name)?;
    let cancel = std::sync::atomic::AtomicBool::new(false);
    for batch in 1..=batches {
        let p = search.step(&cancel)?;
        println!(
            "batch={batch} bytes_scanned={} total_bytes={} utf8_hits={} utf16le_hits={} candidate_count={} done={} status={}",
            p.bytes_scanned,
            p.total_bytes,
            p.utf8_hits,
            p.utf16_hits,
            p.candidate_count,
            p.done,
            p.status
        );
        if p.done {
            break;
        }
    }
    println!(
        "experimental string occurrences only; active-character identity unverified; no supported character/location profile"
    );
    Ok(())
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["combat-check", "--pid", pid] => {
            let mut reader = dcuo_companion::native::Reader::new(pid.parse()?)?;
            reader.set_combat_enabled(true);
            let config = dcuo_companion::combat::Config::ability_test();
            for _ in 0..30 {
                let sample = reader.sample()?;
                if let Some(snapshot) = sample.combat {
                    let result = dcuo_companion::combat::Evaluator::default().evaluate(&config, &snapshot, std::time::Instant::now());
                    if let Some(intent) = result.intent {
                        let started = std::time::Instant::now();
                        dcuo_companion::combat_dispatch::revalidate(&config, &intent, || false)?;
                        println!("read-only dispatch guard passed in {}ms for {:?}; no inputs sent", started.elapsed().as_millis(), intent.action.kind);
                        return Ok(());
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            return Err("No fresh eligible current hostile target in bounded read-only dispatch check; no inputs sent".into());
        },
        ["combat", "--pid", pid, options @ ..] => {
            let samples = match options {
                [] => 5,
                ["--samples", value] => value.parse::<usize>()?,
                _ => return Err("usage: combat --pid PID [--samples 1..240]".into()),
            };
            if !(1..=240).contains(&samples) { return Err("Combat sample count outside 1..240".into()); }
            let mut reader = dcuo_companion::native::Reader::new(pid.parse()?)?;
            reader.set_combat_enabled(true);
            let mut successes = 0;
            for _ in 0..samples {
                let sample = match reader.sample() {
                    Ok(sample) => sample,
                    Err(error) => {
                        println!("Combat sample unavailable: {error}");
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        continue;
                    }
                };
                println!("{}", sample.combat_status);
                if let Some(snapshot) = sample.combat {
                    println!("{}", snapshot.player.ability_status);
                    for ability in &snapshot.player.abilities {
                        println!("slot={} name={} cooldown_ms={:?} resources_ready={:?}", ability.slot, ability.name,
                            ability.cooldown_ms.as_ref().map(|field| field.value), ability.resources_ready.as_ref().map(|field| field.value));
                    }
                    let player = snapshot.player.position.as_ref().ok_or("Missing player position")?;
                    let nearest = snapshot.entities.iter().filter(|entity| entity.npc.as_ref().is_some_and(|field| field.value))
                        .filter_map(|entity| entity.position.as_ref()).map(|position| {
                            player.value.xyz.iter().zip(position.value.xyz).map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt()
                        }).min_by(f64::total_cmp);
                    println!("native_hostile={} native_targetable={}", snapshot.entities.iter().filter(|entity| entity.hostile.as_ref().is_some_and(|field| field.value)).count(), snapshot.entities.iter().filter(|entity| entity.targetable.as_ref().is_some_and(|field| field.value)).count());
                    let target_state = match snapshot.player.target_state.as_ref().map(|field| field.value) {
                        None => "unknown",
                        Some(None) => "empty",
                        Some(Some(_)) => "selected",
                    };
                    println!("capture_ms={} current_target_observed={} target_state={target_state} nearest_npc_game_units={nearest:?}; no game inputs",
                        snapshot.capture_end.duration_since(snapshot.capture_start).as_millis(), snapshot.player.current_target.is_some());
                    let evaluation = dcuo_companion::combat::Evaluator::default().evaluate(&dcuo_companion::combat::Config::ability_test(), &snapshot, std::time::Instant::now());
                    for reason in evaluation.suppressions { println!("rule={:?} blocked={}", reason.rule_id, reason.reason); }
                    successes += 1;
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            if successes == 0 { return Err("No valid combat observations in the bounded probe".into()); }
        },
        ["list"] => {
            let candidates = process::discover()?;
            println!("DCGAME.EXE candidates: {}", candidates.len());
            for c in candidates {
                println!(
                    "pid={} start_ticks={} mapped_game_header_candidate=yes",
                    c.identity.pid, c.identity.start_ticks
                );
            }
            println!("Select an explicit PID to inspect. No supported game profiles.");
        }
        ["inspect", "--pid", pid] => {
            let pid: i32 = pid.parse()?;
            if pid <= 0 {
                return Err("PID must be positive".into());
            }
            let c = process::candidate(pid)?;
            let meta = process::executable_metadata(&c)?;
            println!(
                "pid={} start_ticks={} size={} sha256={} PE_machine=0x{:04x} PE_timestamp={} optional_magic=0x{:04x}",
                pid,
                c.identity.start_ticks,
                meta.size,
                meta.sha256,
                meta.machine,
                meta.timestamp,
                meta.optional_magic
            );
            // Fixed DOS header read only. It establishes access, never field validity.
            let header = memory::read_exact(&c.identity, c.mapping.start, 64)?;
            if !meta.matches_dos_header(&header) {
                return Err("mapped DOS header differs from fingerprinted executable".into());
            }
            println!(
                "bounded_header_access=ok file_header_match=yes bytes=64; unsupported build: no memory profile; character/location unavailable"
            );
        }
        ["self-test"] => {
            memory::self_test()?;
            println!("synthetic self-owned process read passed; game access remains unverified");
        }
        ["search-name", "--pid", pid] => search_name(pid.parse()?, 1)?,
        ["search-name", "--pid", pid, "--batches", batches] => search_name(pid.parse()?, batches.parse()?)?,
        _ => return Err("usage: dcuo-probe list | inspect --pid PID | combat --pid PID | search-name --pid PID [--batches 1..128] (reference on stdin) | self-test".into()),
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("probe: {e}");
        std::process::exit(1);
    }
}
