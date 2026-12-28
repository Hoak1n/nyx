//! Сколько данных держать в пути. Обычный способ (Cubic) считает каждую потерю пробкой и тормозит почти до нуля,
//! а мобильная сеть в роуминге теряет пакеты просто так. Здесь скорость держится по тому, сколько реально дошло.
use noq_proto::{RttEstimator, congestion::*};
use std::{any::Any, collections::VecDeque, sync::Arc, time::{Duration, Instant}};

const MIN: u64 = 24 * 1024; // меньше не опускаемся: на медленной сети это всё ещё малая очередь
const MAX: u64 = 4 << 20;
const FAST: f64 = 5.0; // запас, пока очереди в сети нет: хватает на разгон, даже когда теряется половина
const CALM: f64 = 2.0; // очередь растёт — упёрлись в скорость сети, лишнее слать незачем (трафик платный)
// Наименьшую задержку раз в столько меряем заново (сеть могла смениться). На это время почти не шлём, чтобы своя же
// очередь ушла: иначе за минимум сошла бы задержка вместе с ней, и окно росло бы без конца.
const FORGET: Duration = Duration::from_secs(10);
const PROBE: Duration = Duration::from_millis(200);
const ROUNDS: usize = 8; // помним лучшую скорость за столько кругов туда-обратно

#[derive(Debug, Default)]
pub struct SteadyConfig;

impl ControllerFactory for SteadyConfig {
    fn build(self: Arc<Self>, now: Instant, mtu: u16) -> Box<dyn Controller> {
        Box::new(Steady { cubic: Arc::new(CubicConfig::default()).build(now, mtu), start: now, got: 0, busy: false, rates: VecDeque::new(), rtt: Duration::MAX, since: now, probe: None, queue: false, dead: false })
    }
}

#[derive(Debug)]
struct Steady {
    cubic: Box<dyn Controller>, // самое начало, пока скорость не измерена
    start: Instant,             // начало круга
    got: u64,                   // подтверждено за круг
    busy: bool,                 // за круг хоть раз слали во всю силу — замер честный
    rates: VecDeque<f64>,       // байт/с, последние круги
    rtt: Duration,              // наименьшая задержка
    since: Instant,             // когда её мерили
    probe: Option<(Instant, Duration)>, // меряем заново: с какого момента и что пока вышло
    queue: bool,                // задержка заметно выше наименьшей
    dead: bool,                 // долго не доходит ничего — это уже не случайные потери
}

impl Steady {
    fn steady(&self) -> u64 {
        let best = self.rates.iter().copied().fold(0., f64::max);
        ((best * self.rtt.as_secs_f64() * if self.queue { CALM } else { FAST }) as u64).clamp(MIN, MAX)
    }
}

impl Controller for Steady {
    fn on_sent(&mut self, now: Instant, bytes: u64, pn: u64) { self.cubic.on_sent(now, bytes, pn) }
    fn on_packet_sent(&mut self, now: Instant, bytes: u16, pn: u64) { self.cubic.on_packet_sent(now, bytes, pn) }
    fn on_cwnd_limited(&mut self) { self.cubic.on_cwnd_limited() }
    fn on_ack(&mut self, now: Instant, sent: Instant, bytes: u64, pn: u64, app_limited: bool, rtt: &RttEstimator) {
        self.cubic.on_ack(now, sent, bytes, pn, app_limited, rtt);
        self.dead = false;
        let took = now.saturating_duration_since(sent).max(Duration::from_millis(1));
        if took <= self.rtt { (self.rtt, self.since) = (took, now); }
        match &mut self.probe {
            None if now.saturating_duration_since(self.since) > FORGET => self.probe = Some((now, Duration::MAX)),
            Some((from, least)) if sent >= *from => {
                *least = took.min(*least);
                // очередь уходит за круг, ещё PROBE меряем уже без неё
                if now.saturating_duration_since(*from) > rtt.get() + PROBE {
                    (self.rtt, self.since, self.probe) = (*least, now, None);
                    (self.start, self.got, self.busy) = (now, 0, false);
                }
            }
            _ => {}
        }
        self.queue = rtt.get() > self.rtt.mul_f64(1.25) + Duration::from_millis(20);
        if self.probe.is_some() { return } // шлём нарочно мало — о скорости сети это не говорит
        self.got += bytes;
        self.busy |= !app_limited;
        let took = now.saturating_duration_since(self.start);
        if took < rtt.get() { return }
        let rate = self.got as f64 / took.as_secs_f64();
        // когда слать было нечего, низкая скорость ничего не говорит о сети
        if self.busy || rate > self.rates.iter().copied().fold(0., f64::max) {
            self.rates.push_back(rate);
            if self.rates.len() > ROUNDS { self.rates.pop_front(); }
        }
        (self.start, self.got, self.busy) = (now, 0, false);
    }
    fn on_end_acks(&mut self, now: Instant, in_flight: u64, app_limited: bool, pn: Option<u64>) { self.cubic.on_end_acks(now, in_flight, app_limited, pn) }
    fn on_congestion_event(&mut self, now: Instant, sent: Instant, persistent: bool, ecn: bool, lost: u64, pn: u64) {
        if persistent { self.dead = true; self.rates.clear(); }
        self.cubic.on_congestion_event(now, sent, persistent, ecn, lost, pn)
    }
    fn on_packet_lost(&mut self, bytes: u16, pn: u64, now: Instant) { self.cubic.on_packet_lost(bytes, pn, now) }
    fn on_spurious_congestion_event(&mut self) { self.cubic.on_spurious_congestion_event() }
    fn on_mtu_update(&mut self, mtu: u16) { self.cubic.on_mtu_update(mtu) }
    fn window(&self) -> u64 {
        if self.probe.is_some() { return MIN }
        // Cubic — только пока скорость сети не измерена. Дальше он не нужен: растёт, пока не начнутся потери, а с глубокой
        // очередью их нет — накопил бы секунды задержки, и мышка с экраном отстали бы
        if self.dead || self.rates.is_empty() { return self.cubic.window() }
        self.steady()
    }
    fn clone_box(&self) -> Box<dyn Controller> {
        Box::new(Steady { cubic: self.cubic.clone_box(), rates: self.rates.clone(), ..*self })
    }
    fn initial_window(&self) -> u64 { self.cubic.initial_window() }
    fn into_any(self: Box<Self>) -> Box<dyn Any> { self }
}
