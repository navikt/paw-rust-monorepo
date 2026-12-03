use mulighetsrommet_client::client::MulighetsrommetClient;
use std::sync::Arc;

#[derive(Clone)]
pub struct RouterState {
    pub mulighetsrommet_client: Arc<MulighetsrommetClient>,
}

impl RouterState {
    pub const fn new(mulighetsrommet_client: Arc<MulighetsrommetClient>) -> Self {
        Self {
            mulighetsrommet_client,
        }
    }
}
