// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! Call keys (step 10). The key for a call's media encryption (LiveKit E2EE
//! frame keys) is derived from the chat's MLS secrets: every phone in the chat
//! gets the same key without sending it anywhere, and nobody else (server,
//! LiveKit, removed members) can. When people are added or removed the chat
//! moves to a new epoch and the key changes; phones in a call switch to the
//! key of the epoch the call announces.
use super::*;

const CALL_LABEL: &str = "burumy call v0";

impl<D: DsApi> Device<D> {
    /// (epoch, 32-byte key) for this call in this chat, now.
    pub fn call_key(&self, chat: &str, call_id: &str) -> Result<(u64, Vec<u8>)> {
        let (_, c) = self.chat(chat)?;
        if call_id.is_empty() || call_id.len() > 128 {
            return Err(Error::Other("bad call id"));
        }
        let k = c.mls.export_secret(self.provider.crypto(), CALL_LABEL, call_id.as_bytes(), 32).map_err(mls)?;
        Ok((c.mls.epoch().as_u64(), k))
    }
}

/// Below this many call tickets the phone asks for more at the next sync.
const CALL_TICKETS_LOW: usize = 3;

impl<D: DsApi> Device<D> {
    /// One anonymous call ticket (ticket, output) for the call-pass
    /// service, or None (no server support / none left and the server
    /// can't be reached). The service learns "some Burumy user", not who.
    pub async fn take_call_ticket(&mut self) -> Option<(Vec<u8>, Vec<u8>)> {
        if self.call_stock.is_empty() {
            let _ = self.refill_call_tickets().await;
        }
        let t = self.call_stock.pop()?;
        let _ = self.save();
        Some(t)
    }

    /// Tickets left (tests).
    pub fn call_tickets_left(&self) -> usize {
        self.call_stock.len()
    }

    /// Top up the ticket stock when it runs low (best effort, at sync).
    pub async fn refill_call_tickets_if_low(&mut self) -> Result<()> {
        if self.call_stock.len() >= CALL_TICKETS_LOW {
            return Ok(());
        }
        self.refill_call_tickets().await
    }

    async fn refill_call_tickets(&mut self) -> Result<()> {
        use voprf::{EvaluationElement, Group, Proof, Ristretto255, VoprfClient};
        // The key: the first one seen is kept. A server that gave me my own
        // key could tell my tickets apart, so a different key is refused.
        let pk_bytes = self.ds.call_key(CallKey {}).await?.public;
        if self.call_pin.is_empty() {
            self.call_pin = pk_bytes.clone();
        } else if self.call_pin != pk_bytes {
            return Err(Error::Other("call ticket key changed"));
        }
        let pk = Ristretto255::deserialize_elem(&self.call_pin).map_err(|_| Error::Other("call key"))?;
        let mut rng = rand_core_06::OsRng;
        let mut tickets = vec![];
        let mut clients = vec![];
        let mut blinded = vec![];
        for _ in 0..CALL_TICKETS_PER_ASK {
            let t = self.provider.rand().random_vec(32).map_err(mls)?;
            let b = VoprfClient::<Ristretto255>::blind(&t, &mut rng).map_err(|_| Error::Other("blind"))?;
            blinded.push(b.message.serialize().to_vec());
            clients.push(b.state);
            tickets.push(t);
        }
        let ts = now();
        let sig = self
            .provider
            .crypto()
            .sign(SignatureScheme::ED25519, &call_tickets_sig_text(&self.user, &blinded, ts), &self.uik.0)
            .map_err(mls)?;
        let got = self.ds.call_tickets(CallTickets { user: self.user.clone(), blinded, ts, sig }).await?;
        if got.evaluated.len() != tickets.len() {
            return Err(Error::Other("call tickets answer"));
        }
        let msgs: Vec<EvaluationElement<Ristretto255>> = got
            .evaluated
            .iter()
            .map(|e| EvaluationElement::deserialize(e).map_err(|_| Error::Other("call tickets answer")))
            .collect::<Result<_>>()?;
        let proof = Proof::<Ristretto255>::deserialize(&got.proof).map_err(|_| Error::Other("call tickets proof"))?;
        let outs = VoprfClient::batch_finalize(&tickets, &clients, &msgs, &proof, pk).map_err(|_| Error::Other("call tickets proof"))?;
        let outs: Vec<Vec<u8>> = outs.map(|o| o.map(|o| o.to_vec())).collect::<std::result::Result<_, _>>().map_err(|_| Error::Other("call tickets proof"))?;
        for (t, o) in tickets.into_iter().zip(outs) {
            self.call_stock.push((t, o));
        }
        self.save()
    }
}

impl<D: DsApi> Device<D> {
    /// Today's (or yesterday's) channel day pass, if I have one.
    #[cfg(feature = "test-hooks")]
    #[doc(hidden)]
    pub fn forget_passes_for_test(&mut self) {
        self.passes.clear();
    }

    pub fn channel_pass(&self) -> Option<ChanPass> {
        self.pass_now()
    }

    pub(crate) fn pass_now(&self) -> Option<ChanPass> {
        let today = now() / 86400;
        self.passes.iter().rev().find(|p| p.day == today).or_else(|| self.passes.iter().rev().find(|p| p.day + 1 == today)).cloned()
    }

    /// Ask for today's pass once a day (best effort, at sync).
    pub async fn refill_pass_if_needed(&mut self) -> Result<()> {
        use voprf::{EvaluationElement, Group, Proof, Ristretto255, VoprfClient};
        let today = now() / 86400;
        self.passes.retain(|p| p.day + 1 >= today);
        if self.passes.iter().any(|p| p.day == today) {
            return Ok(());
        }
        let mut rng = rand_core_06::OsRng;
        let t = self.provider.rand().random_vec(32).map_err(mls)?;
        let input = chan_pass_input(today, &t);
        let b = VoprfClient::<Ristretto255>::blind(&input, &mut rng).map_err(|_| Error::Other("blind"))?;
        let blinded = vec![b.message.serialize().to_vec()];
        let ts = now();
        let sig = self
            .provider
            .crypto()
            .sign(SignatureScheme::ED25519, &feed_passes_sig_text(&self.user, today, &blinded, ts), &self.uik.0)
            .map_err(mls)?;
        let got = self.ds.feed_passes(FeedPasses { user: self.user.clone(), day: today, blinded, ts, sig }).await?;
        // A server that gave me a key of my own could tell my passes apart.
        if self.pass_pin.is_empty() {
            self.pass_pin = got.public.clone();
        } else if self.pass_pin != got.public {
            return Err(Error::Other("pass key changed"));
        }
        let pk = Ristretto255::deserialize_elem(&self.pass_pin).map_err(|_| Error::Other("pass key"))?;
        let ev = got.evaluated.first().ok_or(Error::Other("pass answer"))?;
        let msg = EvaluationElement::<Ristretto255>::deserialize(ev).map_err(|_| Error::Other("pass answer"))?;
        let proof = Proof::<Ristretto255>::deserialize(&got.proof).map_err(|_| Error::Other("pass proof"))?;
        let out = VoprfClient::batch_finalize(&[input], &[b.state], &[msg], &proof, pk)
            .map_err(|_| Error::Other("pass proof"))?
            .next()
            .ok_or(Error::Other("pass proof"))?
            .map_err(|_| Error::Other("pass proof"))?;
        self.passes.push(ChanPass { day: today, ticket: t, output: out.to_vec() });
        self.save()
    }
}
