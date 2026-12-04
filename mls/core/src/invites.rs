// SPDX-License-Identifier: LicenseRef-Burumy-Proprietary
//! 하루 초대 200명 (v1 and v2: our server counted invites per person).
//! Here the server must not learn who adds whom, so adding someone takes
//! an anonymous invite pass: each account gets at most
//! INVITE_PASSES_PER_DAY a day, blind-signed (VOPRF, like channel day
//! passes and call tickets), and each pass opens one claim of someone's
//! phones. The server sees a good pass, never whose it is.
//!
//! People who asked to come in don't cost the admin an invite: their join
//! request (or their new phone's rejoin) carries an [Ask] signed by them,
//! which the server checks instead of a pass. Adding my own phones uses an
//! ask of my own.
use super::*;

/// What the person sees when today's invites are used up.
pub const INVITES_USED_UP: &str = "invites used up today";

impl<D: DsApi> Device<D> {
    /// "Whoever shows this may add me" for ASK_SECS (into my join requests
    /// and rejoin asks).
    pub fn my_ask(&self) -> Result<Ask> {
        let nonce = self.provider.rand().random_vec(16).map_err(mls)?;
        let until = now() + ASK_SECS;
        let sig = self.provider.crypto().sign(SignatureScheme::ED25519, &ask_sig_text(&self.user, until, &nonce), &self.uik.0).map_err(mls)?;
        Ok(Ask { until, nonce, sig })
    }

    /// Keep the newest ask someone sent me (in a join request or their
    /// new phone's rejoin), already checked against their key.
    pub(crate) fn remember_ask(&mut self, user: &str, ask: &Ask) -> Result<()> {
        if ask.until < now() {
            return Ok(());
        }
        let k = format!("ask:{user}").into_bytes();
        if let Some(old) = self.db.get(NS_APP, &k)?.and_then(|v| serde_json::from_slice::<Ask>(&v).ok()) {
            if old.until >= ask.until {
                return Ok(());
            }
        }
        self.db.apply(&[(NS_APP, k, Some(serde_json::to_vec(ask).map_err(mls)?))])?;
        Ok(())
    }

    fn ask_of(&self, user: &str) -> Option<Ask> {
        let v = self.db.get(NS_APP, format!("ask:{user}").as_bytes()).ok().flatten()?;
        serde_json::from_slice::<Ask>(&v).ok().filter(|a| a.until >= now())
    }

    /// Take one key package of every phone of `user`, to add them: with
    /// their own ask when they asked to come in, my own ask for my own
    /// phones, else one of my invite passes.
    pub(crate) async fn claim_to_add(&mut self, user: &str) -> Result<ClaimOk> {
        let find = self.find_for(user);
        let ask = if user == self.user { Some(self.my_ask()?) } else { self.ask_of(user) };
        if ask.is_some() {
            match self.ds.claim(Claim { user: user.to_string(), find: find.clone(), pass: None, ask }).await {
                // Their ask ran out or is bad: one of my invites.
                Err(e) if e.code == 403 && user != self.user => {}
                r => return Ok(r?),
            }
        }
        let pass = self.invite_pass().await?;
        match self.ds.claim(Claim { user: user.to_string(), find: find.clone(), pass, ask: None }).await {
            // A pass the server won't take (its key changed, or it was
            // spent from a backup copy of this phone): fresh ones, once.
            Err(e) if e.code == 403 => {
                self.inv_passes.clear();
                self.save()?;
                let pass = self.invite_pass().await?;
                Ok(self.ds.claim(Claim { user: user.to_string(), find, pass, ask: None }).await?)
            }
            r => Ok(r?),
        }
    }

    #[cfg(feature = "test-hooks")]
    #[doc(hidden)]
    pub async fn invite_pass_for_test(&mut self) -> Result<Option<ChanPass>> {
        self.invite_pass().await
    }

    /// One invite pass, getting more when I'm out. None: this server has
    /// no invite rule (it doesn't hand out passes).
    async fn invite_pass(&mut self) -> Result<Option<ChanPass>> {
        let today = now() / 86400;
        self.inv_passes.retain(|p| p.day + 1 >= today);
        if self.inv_passes.is_empty() {
            match self.get_invite_passes(today, INVITE_PASSES_PER_ASK).await {
                // Fewer than a full batch left today: one at a time.
                Err(Error::Ds(e)) if e.code == 429 => match self.get_invite_passes(today, 1).await {
                    Err(Error::Ds(e)) if e.code == 429 => return Err(Error::Other(INVITES_USED_UP)),
                    r => r?,
                },
                Err(Error::Ds(e)) if e.code == 404 => return Ok(None),
                r => r?,
            }
        }
        // Yesterday's first (they stop working tomorrow).
        self.inv_passes.sort_by_key(|p| std::cmp::Reverse(p.day));
        let p = self.inv_passes.pop();
        self.save()?;
        Ok(p)
    }

    async fn get_invite_passes(&mut self, today: u64, n: usize) -> Result<()> {
        use voprf::{EvaluationElement, Group, Proof, Ristretto255, VoprfClient};
        let mut rng = rand_core_06::OsRng;
        let mut inputs = vec![];
        let mut states = vec![];
        let mut blinded = vec![];
        let mut tickets = vec![];
        for _ in 0..n {
            let t = self.provider.rand().random_vec(32).map_err(mls)?;
            let input = invite_pass_input(today, &t);
            let b = VoprfClient::<Ristretto255>::blind(&input, &mut rng).map_err(|_| Error::Other("blind"))?;
            blinded.push(b.message.serialize().to_vec());
            states.push(b.state);
            inputs.push(input);
            tickets.push(t);
        }
        let ts = now();
        let sig = self
            .provider
            .crypto()
            .sign(SignatureScheme::ED25519, &invite_passes_sig_text(&self.user, today, &blinded, ts), &self.uik.0)
            .map_err(mls)?;
        let got = self.ds.invite_passes(InvitePasses { user: self.user.clone(), day: today, blinded, ts, sig }).await?;
        // A server that gave me a key of my own could tell my passes apart.
        if self.inv_pin.is_empty() {
            self.inv_pin = got.public.clone();
        } else if self.inv_pin != got.public {
            return Err(Error::Other("pass key changed"));
        }
        let pk = Ristretto255::deserialize_elem(&self.inv_pin).map_err(|_| Error::Other("pass key"))?;
        let msgs: Vec<EvaluationElement<Ristretto255>> = got
            .evaluated
            .iter()
            .map(|ev| EvaluationElement::<Ristretto255>::deserialize(ev).map_err(|_| Error::Other("pass answer")))
            .collect::<Result<_>>()?;
        if msgs.len() != n {
            return Err(Error::Other("pass answer"));
        }
        let proof = Proof::<Ristretto255>::deserialize(&got.proof).map_err(|_| Error::Other("pass proof"))?;
        let outs = VoprfClient::batch_finalize(&inputs, &states, &msgs, &proof, pk).map_err(|_| Error::Other("pass proof"))?;
        for (t, out) in tickets.into_iter().zip(outs) {
            let out = out.map_err(|_| Error::Other("pass proof"))?;
            self.inv_passes.push(ChanPass { day: today, ticket: t, output: out.to_vec() });
        }
        self.save()
    }
}
