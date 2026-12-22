mod shared;

fn main() {
    println!("{} {}", shared::title(), serde_json::json!(roots::value()));
}
