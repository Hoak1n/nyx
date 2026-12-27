//! Проверка с ПК: road <секретный ключ hex> <номер ПК> — печатает номер телефона и порт, держит дорогу открытой.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let k: Vec<u8> = (0..32).map(|i| u8::from_str_radix(&a[1][i * 2..i * 2 + 2], 16).unwrap()).collect();
    let k: [u8; 32] = k.try_into().unwrap();
    println!("ID {}", nyx_remote::public_id(&k));
    if let Some(pc) = a.get(2) {
        println!("PORT {}", nyx_remote::start(&k, pc).unwrap());
        for _ in 0..600 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            eprintln!("{}", nyx_remote::path());
        }
    }
}
