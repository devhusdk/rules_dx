mod routes;

fn main() {
    routes::list();
}

#[cfg(test)]
mod tests {
    #[test]
    fn lists() {
        super::routes::list();
    }
}
