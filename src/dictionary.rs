use crate::options::Options;
use eframe::egui;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;

#[derive(Default)]
pub struct Lookup {
    word: Option<String>,
    result: String,
    job: Option<mpsc::Receiver<String>>,
    installed: Option<PathBuf>,
}

fn installed_dictionary() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    return Some(PathBuf::from("/usr/bin/open"));
    #[cfg(not(target_os = "macos"))]
    {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let dirs = std::env::split_paths(&path);
        #[cfg(windows)]
        let dirs = dirs.chain(
            ["ProgramFiles", "ProgramFiles(x86)"]
                .into_iter()
                .filter_map(std::env::var_os)
                .flat_map(|d| ["GoldenDict", "GoldenDict-ng"].map(|n| PathBuf::from(&d).join(n))),
        );
        dirs.filter(|dir| dir.is_absolute())
            .flat_map(|dir| {
                ["goldendict-ng", "goldendict", "GoldenDict"]
                    .map(|name| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
            })
            .find(|path| path.is_file())
    }
}
impl Lookup {
    pub fn open(&mut self, word: &str) {
        self.word = Some(word.trim().to_owned());
        self.installed = installed_dictionary();
        self.result.clear();
        self.job = None;
    }
    pub fn active(&self) -> bool {
        self.word.is_some()
    }

    fn search(&mut self, path: PathBuf, word: String, wake: egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        std::thread::spawn(move || {
            let result = std::fs::File::open(path)
                .map_err(|e| e.to_string())
                .and_then(|f| reader_core::dictionary::lookup(f, &word));
            let _ = tx.send(result.unwrap_or_else(|e| e));
            wake.request_repaint();
        });
    }

    pub fn show(&mut self, ctx: &egui::Context, opts: &mut Options) {
        let Some(word) = self.word.clone() else {
            return;
        };
        if let Some(result) = self.job.as_ref().and_then(|j| j.try_recv().ok()) {
            self.result = result;
            self.job = None;
        }
        let modal=egui::Modal::new("offline dictionary".into()).show(ctx, |ui| {
            ui.set_width(350.);
            ui.heading(&word);
            let mut german=opts.dictionary_german;
            ui.horizontal(|ui|{
                ui.selectable_value(&mut german,false,"English");
                ui.selectable_value(&mut german,true,"Deutsch");
            });
            if german!=opts.dictionary_german {
                self.result=opts.update(|o|o.dictionary_german=german).err().map(|e|e.to_string()).unwrap_or_default();
                self.job=None;
            }
            let index=usize::from(german);
            if let Some(path)=opts.dictionaries[index].as_ref(){
                if self.job.is_none() && self.result.is_empty() {
                    self.search(path.clone(),word.clone(),ctx.clone());
                }
                if self.job.is_some(){ui.spinner();}
            } else {
                ui.label("Choose a local StarDict ZIP or a UTF-8 word–definition file with tab-separated columns.");
            }
            egui::ScrollArea::vertical().max_height(ctx.screen_rect().height()*0.4).show(ui,|ui|{
                ui.label(&self.result);
            });
            if let Some(program)=&self.installed {
                if ui.button("Open installed dictionary").clicked() {
                    #[cfg(target_os="macos")]
                    let argument = format!("dict://{}",percent_encoding::utf8_percent_encode(&word,percent_encoding::NON_ALPHANUMERIC));
                    #[cfg(not(target_os="macos"))]
                    let argument = word.trim_start_matches('-').to_string();
                    if let Err(e)=Command::new(program).arg(argument).spawn(){
                        self.result=e.to_string();
                    }
                }
            }
            if ui.button("Choose dictionary…").clicked(){
                if let Some(path)=tinyfiledialogs::open_file_dialog("Offline dictionary","",Some((&["*.zip","*.tsv","*.txt"],"StarDict ZIP or tab-separated text"))){
                    self.result.clear();
                    self.job=None;
                    if let Err(e)=opts.update(|o|o.dictionaries[index]=Some(PathBuf::from(path))){
                        self.result=e.to_string();
                    }
                }
            }
            ui.button("Close").clicked()
        });
        if modal.inner || modal.should_close() {
            self.word = None;
            self.job = None;
        }
    }
}
