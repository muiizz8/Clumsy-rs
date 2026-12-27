use std::collections::VecDeque;

use crate::packet::Packet;

#[derive(Debug, Default)]
pub struct PacketQueue {
    packets: VecDeque<Packet>,
}

impl PacketQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.packets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.packets.is_empty()
    }

    pub fn push_back(&mut self, packet: Packet) {
        self.packets.push_back(packet);
    }

    pub fn push_front(&mut self, packet: Packet) {
        self.packets.push_front(packet);
    }

    pub fn pop_front(&mut self) -> Option<Packet> {
        self.packets.pop_front()
    }

    pub fn pop_back(&mut self) -> Option<Packet> {
        self.packets.pop_back()
    }

    pub fn retain(&mut self, predicate: impl FnMut(&Packet) -> bool) {
        self.packets.retain(predicate);
    }

    /// Removes up to `limit` matching packets starting from the back (most recent),
    /// returning them in removal order.
    pub fn take_matching_from_back(
        &mut self,
        limit: usize,
        predicate: impl Fn(&Packet) -> bool,
    ) -> Vec<Packet> {
        let mut taken = Vec::new();
        let mut index = self.packets.len();
        while index > 0 && taken.len() < limit {
            index -= 1;
            if predicate(&self.packets[index]) {
                if let Some(packet) = self.packets.remove(index) {
                    taken.push(packet);
                }
            }
        }
        taken
    }

    pub fn iter(&self) -> impl Iterator<Item = &Packet> {
        self.packets.iter()
    }

    pub fn drain(&mut self) -> impl Iterator<Item = Packet> + '_ {
        self.packets.drain(..)
    }
}
