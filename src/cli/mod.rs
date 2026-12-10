pub mod build;
pub mod new;
pub mod release;
pub mod watch;

use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::core::Result;

const REACT_COMPILER_HELP: &str =
    "Memoize components and hooks with React Compiler (targets the React 18 runtime)";

#[derive(Parser)]
#[command(
    name = "creator",
    version,
    about = "Build tool for Spicetify v3 modules"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    New {
        #[arg(long)]
        name: Option<String>,

        #[arg(long)]
        dir: Option<PathBuf>,

        #[arg(long)]
        author: Option<String>,

        #[arg(long)]
        description: Option<String>,

        #[arg(long)]
        template: Option<crate::scaffold::ModuleTemplate>,

        #[arg(long, default_value_t = false)]
        force: bool,
    },

    Build {
        #[arg(long)]
        module: Option<String>,

        #[arg(short = 'i', long = "input-dir")]
        input_dir: Option<PathBuf>,

        #[arg(short = 'o', long = "output-dir")]
        output_dir: Option<PathBuf>,

        #[arg(short = 'm', long = "modules", num_args = 1..)]
        modules: Option<Vec<PathBuf>>,

        #[arg(short = 'w', long = "watch", default_value_t = false)]
        watch: bool,

        #[arg(long = "debounce", default_value_t = 500)]
        debounce: u64,

        #[arg(long = "dev", default_value_t = false)]
        dev: bool,

        #[arg(long = "source-map", default_value_t = false)]
        source_map: bool,

        #[arg(long = "react-compiler", default_value_t = false, help = REACT_COMPILER_HELP)]
        react_compiler: bool,
    },

    Release {
        #[arg(value_name = "INPUT_DIRS")]
        inputs: Vec<PathBuf>,

        #[arg(long = "output-dir", default_value = "dist")]
        output_dir: PathBuf,

        #[arg(
            long = "catalog",
            help = "Existing vault.json to merge into and update"
        )]
        catalog: Option<PathBuf>,

        #[arg(long = "dev", default_value_t = false)]
        dev: bool,

        #[arg(long = "react-compiler", default_value_t = false, help = REACT_COMPILER_HELP)]
        react_compiler: bool,

        #[arg(long = "download-base-url")]
        download_base_url: Option<String>,

        #[arg(long = "recommended")]
        recommended: Vec<String>,
    },

    #[command(about = "Watch a workspace of modules with dependency-aware cascading rebuilds")]
    Watch {
        #[arg(short = 'm', long = "modules", num_args = 1..)]
        modules: Vec<PathBuf>,

        #[arg(long = "debounce", default_value_t = 500)]
        debounce: u64,

        #[arg(long = "dev", default_value_t = true)]
        dev: bool,

        #[arg(long = "source-map", default_value_t = false)]
        source_map: bool,

        #[arg(long = "react-compiler", default_value_t = false, help = REACT_COMPILER_HELP)]
        react_compiler: bool,
    },
}

pub fn dispatch(cli: Cli) -> Result<()> {
    init_tracing();
    match cli.command {
        Command::New {
            name,
            dir,
            author,
            description,
            template,
            force,
        } => new::run(crate::scaffold::CliNewOpts {
            name,
            author,
            description,
            template,
            dir,
            force,
        }),
        Command::Build {
            module,
            input_dir,
            output_dir,
            modules,
            watch,
            debounce,
            dev,
            source_map,
            react_compiler,
        } => build::run(crate::cli::build::BuildOpts {
            module,
            input_dir,
            output_dir,
            modules,
            watch,
            debounce,
            dev,
            source_map,
            react_compiler,
        }),
        Command::Release {
            inputs,
            output_dir,
            catalog,
            dev,
            react_compiler,
            download_base_url,
            recommended,
        } => release::run(crate::cli::release::ReleaseOpts {
            inputs,
            output_dir,
            catalog,
            dev,
            react_compiler,
            download_base_url,
            recommended,
        }),
        Command::Watch {
            modules,
            debounce,
            dev,
            source_map,
            react_compiler,
        } => watch::run(crate::cli::watch::WatchOpts {
            modules,
            debounce,
            dev,
            source_map,
            react_compiler,
        }),
    }
}

fn init_tracing() {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    if let Err(error) = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init()
    {
        eprintln!("failed to initialize tracing: {error}");
    }
}
