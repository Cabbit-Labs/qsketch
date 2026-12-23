//! `qsketch-mcp`: qsketch's MCP server alone, with no window code in it, for a machine without a screen. The same
//! server as `qsketch --mcp`.

fn main() {
    let (stdin, stdout) = (std::io::stdin(), std::io::stdout());
    if let Err(e) = qsketch_mcp::serve(stdin.lock(), stdout.lock()) {
        eprintln!("qsketch-mcp: {e:#}");
        std::process::exit(1);
    }
}
