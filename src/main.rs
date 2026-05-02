use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([580.0, 700.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Rust CPU Benchmark",
        options,
        Box::new(|_cc| Ok(Box::new(App::default()))),
    )
}

// ─── CPU Info ──────────────────────────────────────────────────────────

struct CpuInfo {
    model_name: String,
    physical_cores: String,
    logical_cores: usize,
    cpu_mhz: String,
    cache_size: String,
    flags: String,
}

fn read_cpu_info() -> CpuInfo {
    let logical_cores = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    let content = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();

    let mut model_name = String::new();
    let mut physical_cores = String::new();
    let mut cpu_mhz = String::new();
    let mut cache_size = String::new();
    let mut flags = String::new();

    for line in content.lines() {
        if let Some(val) = line.strip_prefix("model name") {
            if model_name.is_empty() {
                model_name = val.trim().trim_start_matches(':').trim().to_string();
            }
        } else if let Some(val) = line.strip_prefix("cpu cores") {
            if physical_cores.is_empty() {
                physical_cores = val.trim().trim_start_matches(':').trim().to_string();
            }
        } else if let Some(val) = line.strip_prefix("cpu MHz") {
            if cpu_mhz.is_empty() {
                cpu_mhz = val.trim().trim_start_matches(':').trim().to_string();
            }
        } else if let Some(val) = line.strip_prefix("cache size") {
            if cache_size.is_empty() {
                cache_size = val.trim().trim_start_matches(':').trim().to_string();
            }
        } else if let Some(val) = line.strip_prefix("flags") {
            if flags.is_empty() {
                let raw = val.trim().trim_start_matches(':').trim();
                let key_flags: Vec<&str> = raw
                    .split_whitespace()
                    .filter(|f| {
                        matches!(
                            *f,
                            "sse"
                                | "sse2"
                                | "sse4_1"
                                | "sse4_2"
                                | "avx"
                                | "avx2"
                                | "avx512f"
                                | "aes"
                                | "fma"
                                | "bmi1"
                                | "bmi2"
                                | "lm"
                                | "vmx"
                                | "svm"
                        )
                    })
                    .collect();
                flags = key_flags.join(", ");
            }
        }
    }

    CpuInfo {
        model_name,
        physical_cores,
        logical_cores,
        cpu_mhz,
        cache_size,
        flags,
    }
}

// ─── Live benchmark state ──────────────────────────────────────────────

#[derive(Clone, Default)]
struct LiveBenchState {
    /// Current test name
    current_test: String,
    /// Progress 0.0..1.0 for current test
    current_progress: f32,
    /// Completed test results: (name, duration, score)
    completed: Vec<(String, Duration, f64)>,
    /// Overall progress 0.0..1.0
    overall_progress: f32,
    /// Whether benchmark is done
    done: bool,
    /// Final multi-thread result
    multi_result: Option<(Duration, f64)>,
    /// Number of CPUs
    num_cpus: usize,
}

// ─── Stress live state ─────────────────────────────────────────────────

#[derive(Clone, Default)]
struct StressLiveState {
    elapsed: f64,
    total_secs: f64,
    /// Operations per second (aggregate across all threads)
    ops_per_sec: f64,
    /// Per-second samples for the chart: (elapsed_secs, ops_per_sec)
    samples: Vec<(f64, f64)>,
}

// ─── App ───────────────────────────────────────────────────────────────

struct App {
    cpu_info: Option<CpuInfo>,
    // Benchmark
    bench_state: Arc<Mutex<LiveBenchState>>,
    bench_running: bool,
    // Stress
    stress_running: bool,
    stress_duration_secs: u32,
    stress_state: Arc<Mutex<StressLiveState>>,
    stress_stop: Option<Arc<AtomicBool>>,
    stress_done: bool,
    stress_total_secs: u32,
    // Tab
    tab: Tab,
}

impl Default for App {
    fn default() -> Self {
        Self {
            cpu_info: None,
            bench_state: Arc::new(Mutex::new(LiveBenchState::default())),
            bench_running: false,
            stress_running: false,
            stress_duration_secs: 30,
            stress_state: Arc::new(Mutex::new(StressLiveState::default())),
            stress_stop: None,
            stress_done: false,
            stress_total_secs: 30,
            tab: Tab::Benchmark,
        }
    }
}

#[derive(Default, PartialEq)]
enum Tab {
    #[default]
    Benchmark,
    Stress,
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.cpu_info.is_none() {
            self.cpu_info = Some(read_cpu_info());
        }

        // Poll benchmark
        if self.bench_running {
            let done = self.bench_state.lock().unwrap().done;
            if done {
                self.bench_running = false;
            }
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        // Poll stress
        if self.stress_running {
            let st = self.stress_state.lock().unwrap();
            if st.elapsed >= st.total_secs {
                drop(st);
                self.stress_running = false;
                self.stress_done = true;
                self.stress_stop = None;
            }
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                ui.heading("⚡ Rust CPU Benchmark");
                ui.add_space(2.0);

                let num_cpus = thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(1);

                // CPU Info panel
                if let Some(ref info) = self.cpu_info {
                    egui::Frame::default()
                        .fill(egui::Color32::from_rgb(30, 34, 42))
                        .corner_radius(8.0)
                        .inner_margin(10.0)
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                if !info.model_name.is_empty() {
                                    ui.strong(&info.model_name);
                                }
                                ui.add_space(4.0);
                                egui::Grid::new("cpu_info_grid")
                                    .num_columns(2)
                                    .spacing([16.0, 3.0])
                                    .show(ui, |ui| {
                                        ui.label("Logical threads:");
                                        ui.label(format!("{}", info.logical_cores));
                                        ui.end_row();
                                        if !info.physical_cores.is_empty() {
                                            ui.label("Physical cores:");
                                            ui.label(&info.physical_cores);
                                            ui.end_row();
                                        }
                                        if !info.cpu_mhz.is_empty() {
                                            ui.label("Clock speed:");
                                            ui.label(format!("{} MHz", info.cpu_mhz));
                                            ui.end_row();
                                        }
                                        if !info.cache_size.is_empty() {
                                            ui.label("Cache:");
                                            ui.label(&info.cache_size);
                                            ui.end_row();
                                        }
                                        if !info.flags.is_empty() {
                                            ui.label("Extensions:");
                                            ui.label(&info.flags);
                                            ui.end_row();
                                        }
                                    });
                            });
                        });
                }

                ui.add_space(8.0);

                // Tab bar
                ui.horizontal(|ui| {
                    let b_style = if self.tab == Tab::Benchmark {
                        egui::Button::new("📊 Benchmark").min_size(egui::vec2(140.0, 30.0))
                    } else {
                        egui::Button::new("📊 Benchmark")
                            .min_size(egui::vec2(140.0, 30.0))
                            .fill(egui::Color32::TRANSPARENT)
                    };
                    if ui.add(b_style).clicked() {
                        self.tab = Tab::Benchmark;
                    }
                    let s_style = if self.tab == Tab::Stress {
                        egui::Button::new("🔥 Stress Test").min_size(egui::vec2(140.0, 30.0))
                    } else {
                        egui::Button::new("🔥 Stress Test")
                            .min_size(egui::vec2(140.0, 30.0))
                            .fill(egui::Color32::TRANSPARENT)
                    };
                    if ui.add(s_style).clicked() {
                        self.tab = Tab::Stress;
                    }
                });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);

                match self.tab {
                    Tab::Benchmark => self.show_benchmark(ui, ctx, num_cpus),
                    Tab::Stress => self.show_stress(ui, ctx, num_cpus),
                }
            });
        });
    }
}

impl App {
    fn show_benchmark(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, num_cpus: usize) {
        let btn_text = if self.bench_running {
            "⏳ Running..."
        } else {
            "▶  Run Benchmark"
        };
        let btn = ui.add_enabled(
            !self.bench_running,
            egui::Button::new(btn_text).min_size(egui::vec2(220.0, 36.0)),
        );
        if btn.clicked() {
            self.bench_running = true;
            let state = LiveBenchState {
                num_cpus,
                ..Default::default()
            };
            *self.bench_state.lock().unwrap() = state;

            let bench_state = self.bench_state.clone();
            thread::spawn(move || {
                run_live_benchmark(num_cpus, bench_state);
            });
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        ui.add_space(10.0);

        // Read live state
        let state = self.bench_state.lock().unwrap().clone();

        // Overall progress bar
        if self.bench_running || state.done {
            let bar = egui::ProgressBar::new(state.overall_progress).text(format!(
                "{:.0}%",
                state.overall_progress * 100.0
            ));
            ui.add(bar);
            ui.add_space(4.0);

            if !state.current_test.is_empty() && !state.done {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!("Running: {}", state.current_test));
                });
                // Per-test progress
                let test_bar =
                    egui::ProgressBar::new(state.current_progress).show_percentage();
                ui.add(test_bar);
            }
            ui.add_space(8.0);
        }

        // Completed results (live updating)
        if !state.completed.is_empty() {
            ui.strong("Results");
            ui.add_space(4.0);

            egui::Frame::default()
                .fill(egui::Color32::from_rgb(25, 28, 35))
                .corner_radius(6.0)
                .inner_margin(8.0)
                .show(ui, |ui| {
                    egui::Grid::new("live_results_grid")
                        .num_columns(3)
                        .spacing([16.0, 5.0])
                        .show(ui, |ui| {
                            // Header
                            ui.strong("Test");
                            ui.strong("Time");
                            ui.strong("Score");
                            ui.end_row();

                            for (name, dur, sc) in &state.completed {
                                ui.label(name);
                                ui.label(format!("{:.2?}", dur));
                                // Color code score
                                let color = score_color(*sc);
                                ui.colored_label(color, format!("{:.0}", sc));
                                ui.end_row();
                            }
                        });
                });

            // Running total score
            let total_score: f64 = state.completed.iter().map(|(_, _, s)| s).sum();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.strong("Current Score: ");
                let color = score_color(total_score);
                ui.colored_label(
                    color,
                    egui::RichText::new(format!("{:.0}", total_score))
                        .size(22.0)
                        .strong(),
                );
            });
        }

        // Final summary
        if state.done {
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            let single_score: f64 = state.completed.iter().map(|(_, _, s)| s).sum();

            if let Some((multi_dur, multi_score)) = state.multi_result {
                egui::Frame::default()
                    .fill(egui::Color32::from_rgb(20, 50, 20))
                    .corner_radius(8.0)
                    .inner_margin(12.0)
                    .show(ui, |ui| {
                        ui.strong("🏁 Benchmark Complete");
                        ui.add_space(6.0);
                        egui::Grid::new("final_grid")
                            .num_columns(2)
                            .spacing([20.0, 6.0])
                            .show(ui, |ui| {
                                ui.label("Single-thread score:");
                                let c = score_color(single_score);
                                ui.colored_label(
                                    c,
                                    egui::RichText::new(format!("{:.0}", single_score))
                                        .size(18.0)
                                        .strong(),
                                );
                                ui.end_row();

                                ui.label(format!("Multi-thread ({}t):", state.num_cpus));
                                let c = score_color(multi_score);
                                ui.colored_label(
                                    c,
                                    egui::RichText::new(format!("{:.0}", multi_score))
                                        .size(18.0)
                                        .strong(),
                                );
                                ui.end_row();

                                ui.label("Multi-thread time:");
                                ui.label(format!("{:.2?}", multi_dur));
                                ui.end_row();

                                let scaling = single_score / multi_score.max(1.0);
                                ui.label("Scaling factor:");
                                ui.label(format!("{:.2}x", scaling));
                                ui.end_row();
                            });
                    });
            }
        }
    }

    fn show_stress(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, num_cpus: usize) {
        ui.label("Stress all CPU cores at 100% load for a chosen duration.");
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.label("Duration (seconds):");
            ui.add_enabled(
                !self.stress_running,
                egui::DragValue::new(&mut self.stress_duration_secs)
                    .speed(1)
                    .range(5..=600)
                    .suffix(" s"),
            );
        });

        if self.stress_duration_secs == 0 {
            self.stress_duration_secs = 30;
        }

        ui.add_space(10.0);

        ui.horizontal(|ui| {
            if !self.stress_running {
                if ui
                    .add(
                        egui::Button::new("🔥 Start Stress Test")
                            .min_size(egui::vec2(180.0, 36.0)),
                    )
                    .clicked()
                {
                    self.stress_running = true;
                    self.stress_done = false;
                    self.stress_total_secs = self.stress_duration_secs;
                    let stop = Arc::new(AtomicBool::new(false));
                    self.stress_stop = Some(stop.clone());

                    let live = Arc::new(Mutex::new(StressLiveState {
                        total_secs: self.stress_duration_secs as f64,
                        ..Default::default()
                    }));
                    self.stress_state = live.clone();

                    let dur = self.stress_duration_secs;
                    thread::spawn(move || {
                        run_stress_live(num_cpus, dur, stop, live);
                    });
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
            } else {
                if ui
                    .add(
                        egui::Button::new("⏹ Stop")
                            .min_size(egui::vec2(120.0, 36.0))
                            .fill(egui::Color32::from_rgb(200, 60, 60)),
                    )
                    .clicked()
                {
                    if let Some(ref stop) = self.stress_stop {
                        stop.store(true, Ordering::Relaxed);
                    }
                }
            }
        });

        ui.add_space(12.0);

        let st = self.stress_state.lock().unwrap().clone();

        if self.stress_running || self.stress_done {
            // Progress bar
            let progress = (st.elapsed / st.total_secs).min(1.0) as f32;
            let bar = egui::ProgressBar::new(progress)
                .text(format!("{:.1}s / {:.0}s", st.elapsed, st.total_secs));
            ui.add(bar);
            ui.add_space(8.0);

            // Real-time score display
            if self.stress_running {
                ui.horizontal(|ui| {
                    ui.strong("Live Score: ");
                    let color = score_color(st.ops_per_sec / 1000.0);
                    ui.colored_label(
                        color,
                        egui::RichText::new(format!("{:.1}M ops/s", st.ops_per_sec / 1_000_000.0))
                            .size(24.0)
                            .strong(),
                    );
                });
                ui.add_space(4.0);
                ui.label(format!(
                    "All {} cores at 100% load",
                    num_cpus
                ));
            }

            // Mini chart of ops/sec over time
            if st.samples.len() >= 2 {
                ui.add_space(8.0);
                ui.strong("Performance over time:");
                ui.add_space(4.0);

                let chart_height = 100.0;
                let (response, painter) =
                    ui.allocate_painter(egui::vec2(ui.available_width(), chart_height), egui::Sense::hover());
                let rect = response.rect;

                // Background
                painter.rect_filled(rect, 4.0, egui::Color32::from_rgb(20, 22, 28));

                if !st.samples.is_empty() {
                    let max_ops = st.samples.iter().map(|(_, o)| *o).fold(0.0f64, f64::max);
                    let min_ops = st.samples.iter().map(|(_, o)| *o).fold(f64::MAX, f64::min);
                    let range = (max_ops - min_ops).max(1.0);

                    let points: Vec<egui::Pos2> = st
                        .samples
                        .iter()
                        .map(|(t, o)| {
                            let x = rect.left()
                                + (*t / st.total_secs).min(1.0) as f32 * rect.width();
                            let y = rect.bottom()
                                - ((o - min_ops) / range) as f32 * rect.height();
                            egui::pos2(x, y)
                        })
                        .collect();

                    // Draw filled area
                    if points.len() >= 2 {
                        let mut fill_points = points.clone();
                        fill_points.push(egui::pos2(points.last().unwrap().x, rect.bottom()));
                        fill_points.push(egui::pos2(points[0].x, rect.bottom()));
                        painter.add(egui::Shape::convex_polygon(
                            fill_points,
                            egui::Color32::from_rgb(0, 100, 200).linear_multiply(0.3),
                            egui::Stroke::NONE,
                        ));

                        // Draw line
                        for w in points.windows(2) {
                            painter.line_segment(
                                [w[0], w[1]],
                                egui::Stroke::new(2.0, egui::Color32::from_rgb(0, 150, 255)),
                            );
                        }
                    }

                    // Y-axis labels
                    painter.text(
                        egui::pos2(rect.left() + 4.0, rect.top() + 2.0),
                        egui::Align2::LEFT_TOP,
                        format!("{:.1}M", max_ops / 1_000_000.0),
                        egui::FontId::proportional(10.0),
                        egui::Color32::GRAY,
                    );
                    painter.text(
                        egui::pos2(rect.left() + 4.0, rect.bottom() - 12.0),
                        egui::Align2::LEFT_BOTTOM,
                        format!("{:.1}M", min_ops / 1_000_000.0),
                        egui::FontId::proportional(10.0),
                        egui::Color32::GRAY,
                    );
                }
            }

            // Final result
            if self.stress_done && !self.stress_running {
                ui.add_space(8.0);
                ui.strong("✅ Stress test completed!");
                if let Some((_, ops)) = st.samples.last() {
                    let avg: f64 =
                        st.samples.iter().map(|(_, o)| o).sum::<f64>() / st.samples.len() as f64;
                    ui.label(format!(
                        "Average: {:.2}M ops/s | Peak: {:.2}M ops/s",
                        avg / 1_000_000.0,
                        ops / 1_000_000.0
                    ));
                }
            }
        }
    }
}

// ─── Live benchmark runner ─────────────────────────────────────────────

fn run_live_benchmark(num_cpus: usize, state: Arc<Mutex<LiveBenchState>>) {
    let tests: Vec<(&str, Box<dyn FnOnce() -> (Duration, f64) + Send>)> = vec![
        (
            "Integer ops (500M)",
            Box::new(|| {
                let d = bench_integer_ops(500_000_000);
                (d, score(d))
            }),
        ),
        (
            "Float ops (500M)",
            Box::new(|| {
                let d = bench_float_ops(500_000_000);
                (d, score(d))
            }),
        ),
        (
            "Prime sieve (5M)",
            Box::new(|| {
                let d = bench_prime_sieve(5_000_000);
                (d, score(d))
            }),
        ),
        (
            "Fibonacci(45)",
            Box::new(|| {
                let d = bench_fibonacci(45);
                (d, score(d))
            }),
        ),
    ];

    let total = tests.len() + 1; // +1 for multi-thread

    for (i, (name, bench_fn)) in tests.into_iter().enumerate() {
        {
            let mut s = state.lock().unwrap();
            s.current_test = name.to_string();
            s.current_progress = 0.0;
            s.overall_progress = i as f32 / total as f32;
        }

        // Simulate progress with a timer in background
        let progress_state = state.clone();
        let _test_name = name.to_string();
        let running = Arc::new(AtomicBool::new(true));
        let running_clone = running.clone();

        let progress_thread = thread::spawn(move || {
            // Estimate ~2s per test for progress animation
            let est = Duration::from_secs_f64(2.0);
            let start = Instant::now();
            while running_clone.load(Ordering::Relaxed) {
                let p = (start.elapsed().as_secs_f64() / est.as_secs_f64()).min(0.95) as f32;
                let mut s = progress_state.lock().unwrap();
                s.current_progress = p;
                drop(s);
                thread::sleep(Duration::from_millis(50));
            }
        });

        let (dur, sc) = bench_fn();

        running.store(false, Ordering::Relaxed);
        progress_thread.join().unwrap();

        {
            let mut s = state.lock().unwrap();
            s.current_progress = 1.0;
            s.completed.push((name.to_string(), dur, sc));
            s.overall_progress = (i + 1) as f32 / total as f32;
        }
    }

    // Multi-thread test
    {
        let mut s = state.lock().unwrap();
        s.current_test = format!("Multi-thread ({}t) prime sieve", num_cpus);
        s.current_progress = 0.0;
        s.overall_progress = (total - 1) as f32 / total as f32;
    }

    let progress_state = state.clone();
    let running = Arc::new(AtomicBool::new(true));
    let running_clone = running.clone();
    let progress_thread = thread::spawn(move || {
        let est = Duration::from_secs_f64(2.0);
        let start = Instant::now();
        while running_clone.load(Ordering::Relaxed) {
            let p = (start.elapsed().as_secs_f64() / est.as_secs_f64()).min(0.95) as f32;
            let mut s = progress_state.lock().unwrap();
            s.current_progress = p;
            drop(s);
            thread::sleep(Duration::from_millis(50));
        }
    });

    let multi_dur = bench_multithreaded(num_cpus, 5_000_000);
    let multi_score = score(multi_dur);

    running.store(false, Ordering::Relaxed);
    progress_thread.join().unwrap();

    {
        let mut s = state.lock().unwrap();
        s.current_progress = 1.0;
        s.overall_progress = 1.0;
        s.multi_result = Some((multi_dur, multi_score));
        s.done = true;
    }
}

// ─── Stress test with live metrics ─────────────────────────────────────

fn run_stress_live(
    num_cpus: usize,
    duration_secs: u32,
    stop: Arc<AtomicBool>,
    live: Arc<Mutex<StressLiveState>>,
) {
    let deadline = Instant::now() + Duration::from_secs(duration_secs as u64);
    let start = Instant::now();

    // Shared atomic counter for ops
    let ops_counter = Arc::new(std::sync::atomic::AtomicU64::new(0));

    let handles: Vec<_> = (0..num_cpus)
        .map(|_| {
            let stop = stop.clone();
            let counter = ops_counter.clone();
            thread::spawn(move || {
                let mut local_ops: u64 = 0;
                while !stop.load(Ordering::Relaxed) && Instant::now() < deadline {
                    let mut x: u64 = 1;
                    let mut y: f64 = 1.0;
                    for i in 1..=1_000_000u64 {
                        x = x.wrapping_mul(6364136223846793005).wrapping_add(i);
                        y = y * 1.00000001 + (i as f64).sqrt();
                    }
                    std::hint::black_box((x, y));
                    local_ops += 1_000_000;
                }
                counter.fetch_add(local_ops, Ordering::Relaxed);
            })
        })
        .collect();

    // Monitor loop
    let mut last_ops = 0u64;
    let mut last_time = Instant::now();

    loop {
        thread::sleep(Duration::from_millis(500));
        let now = Instant::now();
        let elapsed = start.elapsed().as_secs_f64();
        let current_ops = ops_counter.load(Ordering::Relaxed);

        let dt = last_time.elapsed().as_secs_f64();
        let ops_delta = current_ops.saturating_sub(last_ops);
        let ops_per_sec = if dt > 0.0 {
            ops_delta as f64 / dt
        } else {
            0.0
        };

        {
            let mut st = live.lock().unwrap();
            st.elapsed = elapsed;
            st.ops_per_sec = ops_per_sec;
            st.samples.push((elapsed, ops_per_sec));
        }

        last_ops = current_ops;
        last_time = now;

        if stop.load(Ordering::Relaxed) || elapsed >= duration_secs as f64 {
            break;
        }
    }

    stop.store(true, Ordering::Relaxed);
    for h in handles {
        h.join().unwrap();
    }

    let final_ops = ops_counter.load(Ordering::Relaxed);
    let total_time = start.elapsed().as_secs_f64();
    let avg_ops = final_ops as f64 / total_time;

    let mut st = live.lock().unwrap();
    st.elapsed = total_time;
    st.ops_per_sec = avg_ops;
}

// ─── Benchmark functions ───────────────────────────────────────────────

fn bench_integer_ops(iters: u64) -> Duration {
    let start = Instant::now();
    let mut x: u64 = 1;
    for i in 1..=iters {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(i);
    }
    std::hint::black_box(x);
    start.elapsed()
}

fn bench_float_ops(iters: u64) -> Duration {
    let start = Instant::now();
    let mut x: f64 = 1.0;
    for i in 1..=iters {
        x = x * 1.0000001 + (i as f64).sqrt();
    }
    std::hint::black_box(x);
    start.elapsed()
}

fn bench_prime_sieve(limit: usize) -> Duration {
    let start = Instant::now();
    let mut sieve = vec![true; limit + 1];
    sieve[0] = false;
    if limit > 0 {
        sieve[1] = false;
    }
    let mut i = 2;
    while i * i <= limit {
        if sieve[i] {
            let mut j = i * i;
            while j <= limit {
                sieve[j] = false;
                j += i;
            }
        }
        i += 1;
    }
    let count = sieve.iter().filter(|&&p| p).count();
    std::hint::black_box(count);
    start.elapsed()
}

fn fib(n: u64) -> u64 {
    if n <= 1 {
        return n;
    }
    fib(n - 1) + fib(n - 2)
}

fn bench_fibonacci(n: u64) -> Duration {
    let start = Instant::now();
    let result = fib(n);
    std::hint::black_box(result);
    start.elapsed()
}

fn bench_multithreaded(threads: usize, limit: usize) -> Duration {
    let start = Instant::now();
    let handles: Vec<_> = (0..threads)
        .map(|_| {
            thread::spawn(move || {
                bench_prime_sieve(limit);
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    start.elapsed()
}

fn score(d: Duration) -> f64 {
    let ms = d.as_secs_f64() * 1000.0;
    if ms == 0.0 {
        return 1_000_000.0;
    }
    1_000_000.0 / ms
}

fn score_color(s: f64) -> egui::Color32 {
    if s > 500.0 {
        egui::Color32::from_rgb(0, 230, 118) // green – fast
    } else if s > 100.0 {
        egui::Color32::from_rgb(255, 235, 59) // yellow – ok
    } else {
        egui::Color32::from_rgb(255, 82, 82) // red – slow
    }
}