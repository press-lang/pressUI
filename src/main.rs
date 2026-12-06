//! pressUI plugin executable entry point.

use pressui::plugin;
use press_plugin::cli;

fn main() -> std::io::Result<()> {
    cli(plugin)
}