mod client;
mod config;
mod wsse;

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "fs",
    about = "A CLI tool for Hatena Fotolife",
    version,
    propagate_version = true
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Upload an image to Hatena Fotolife
    Upload {
        /// Image file path
        #[arg(required = true, value_name = "FILE")]
        file: PathBuf,

        /// Image title
        #[arg(long, short)]
        title: Option<String>,

        /// Fotolife folder name
        #[arg(long, short)]
        folder: Option<String>,
    },

    /// List recent images
    #[command(alias = "ls")]
    List,

    /// Delete an image
    #[command(alias = "rm")]
    Delete {
        /// Edit URL of the image to delete
        #[arg(required = true, value_name = "EDIT_URL")]
        edit_url: String,
    },
}

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let credential = config::load(None)?;
    let client = client::FotolifeClient::new(credential);

    match cli.command {
        Commands::Upload {
            file,
            title,
            folder,
        } => {
            let result = client.upload(&file, title.as_deref(), folder.as_deref())?;
            println!("{}", result.image_url);
            if !result.syntax.is_empty() {
                eprintln!("syntax: {}", result.syntax);
            }
            Ok(())
        }
        Commands::List => {
            let entries = client.list()?;
            for entry in &entries {
                println!(
                    "{}\t{}\t{}\t{}",
                    entry.issued, entry.title, entry.image_url, entry.edit_url
                );
            }
            Ok(())
        }
        Commands::Delete { edit_url } => {
            client.delete(&edit_url)?;
            eprintln!("Deleted: {}", edit_url);
            Ok(())
        }
    }
}
