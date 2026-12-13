//! pressUI plugin executable entry point.

use press_plugin::cli;
use pressui::plugin;

fn main() -> std::io::Result<()> {
    cli(plugin)
}
