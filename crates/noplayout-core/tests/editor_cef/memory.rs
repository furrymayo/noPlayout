//! Test-only RSS observation during a dispatched native capture; no production sampling change.
pub async fn sample(pid: u32) -> Option<(u64, u64, std::time::Instant)> {
    tokio::task::spawn_blocking(move || {
        let mut system = sysinfo::System::new().ok()?;
        system.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::All,
            true,
            sysinfo::ProcessRefreshKind::nothing().with_memory(),
        );
        let root = sysinfo::Pid::from_u32(pid);
        let root_bytes = system.process(root)?.memory();
        let mut tree = vec![root];
        let mut index = 0;
        while index < tree.len() {
            let parent = tree[index];
            for (id, process) in system.processes() {
                if process.parent() == Some(parent) && !tree.contains(id) {
                    tree.push(*id);
                }
            }
            index += 1;
        }
        let tree_bytes: u64 = tree
            .iter()
            .filter_map(|id| system.process(*id))
            .map(|process| process.memory())
            .sum();
        Some((root_bytes, tree_bytes, std::time::Instant::now()))
    })
    .await
    .expect("RSS observer task")
}
