use super::*;
use crate::screens::load::Wish;
use tsuta_shell::system::{
    autorun,
    programs::{Group, Id, Member, Usage},
};
use tsuta_shell::windows::Program;

pub fn programs(state: &mut State, count: usize) {
    let mut running = vec![];
    let mut startup = vec![];
    let names = apps();
    for i in 0..count {
        let (name, label) = names[i % names.len()];
        let (key, label) = if count > 10 && i.is_multiple_of(4) {
            let title =
                either("온실 환경과 생육 변화를 기록하는 프로그램", "Long term greenhouse environment and growth records");
            (format!("greenhouse-{i}"), format!("{title} {}", i + 1))
        } else if i >= names.len() {
            (format!("{name}-{i}"), format!("{label} {}", i + 1))
        } else {
            (name.to_owned(), label.to_owned())
        };
        state.programs.names.insert(key.clone(), label.clone());
        let program = Arc::new(Program { key: key.clone(), path: None, app_id: None });
        let cpu = [0.021, 0.085, 0.009, 0.012, 0.006, 0.001, 0.003, 0.029, 0.005, 0.][i % 10] / (1 + i / 10) as f32;
        let memory = [174, 1552, 241, 411, 970, 76, 214, 522, 322, 24][i % 10] * 1_048_576u64;
        let gpu = [0.012, 0.021, 0.001, 0.005, 0., 0., 0., 0.043, 0.006, 0.][i % 10];
        let usage = Usage { cpu: Some(cpu), memory: Some(memory), gpu: Some(gpu) };
        let n = if i == 1 { 3 } else { 1 };
        let members = (0..n)
            .map(|j| Member {
                id: Id { pid: 2024 + 40 * i as u32 + 4 * j, started: 1 },
                image: format!("{}.exe", name.trim_end_matches(".exe")).into(),
                usage: Usage { cpu: Some(cpu / n as f32), memory: Some(memory / u64::from(n)), gpu: Some(gpu / n as f32) },
                protected: i == 4,
            })
            .collect();
        running.push(Group { program: program.clone(), members, usage });
        let source = match i % 4 {
            1 => autorun::Source::Package,
            2 => autorun::Source::Folder,
            _ => autorun::Source::Run,
        };
        let key = autorun::Key { source, machine: i % 4 == 3, name: key };
        startup.push(autorun::Entry {
            settings: key.machine || source == autorun::Source::Package,
            key,
            label,
            program,
            on: i % 3 != 2,
        });
    }
    state.programs.running = Some(running);
    state.programs.startup = Some(startup);
    let total = state.load.unwrap_or_default();
    for i in 0..60 {
        let x = (59 - i) as f32;
        let peak = |at: f32, w: f32| (-((x - at) / w).powi(2)).exp();
        let processor = 0.17 + 0.03 * (x * 1.2).sin() + 0.34 * peak(24., 6.) + 0.17 * peak(46., 3.);
        let memory_used = 46 + (4. * peak(37., 19.)) as u64;
        let gpu = 0.09 + 0.018 * (x * 0.8).sin() + 0.49 * peak(30., 4.) + 0.14 * peak(18., 2.);
        state.programs.remember(LoadState { processor, memory_used, graphics: Some(gpu), ..total });
    }
}

pub(super) fn action(state: &mut State, wish: Wish, reply: &mut Reply) {
    match wish {
        Wish::Close(key, ..) => {
            if let Some(list) = &mut state.programs.running {
                list.retain(|g| g.program.key != key || g.protected());
            }
        }
        Wish::Switch(key, on) => {
            if let Some(row) = state.programs.startup.iter_mut().flatten().find(|e| e.key == key && !e.settings) {
                row.on = on;
            }
        }
        Wish::Visit(Some(_)) if state.programs.running.is_none() => programs(state, 9),
        _ => return,
    }
    reply.change(What::Programs);
}
