use std::ops::ControlFlow;
use tiltak_kafka_adapter::logic::batch::process::BatchProcessor;
use tiltak_kafka_adapter::model::dao::tiltak_synk::BatchTiltakSynkRow;
use uuid::Uuid;

pub struct TestBatchProcessor<F>(pub F);

impl<F> BatchProcessor for TestBatchProcessor<F>
where
    F: FnMut(Vec<BatchTiltakSynkRow>) -> ControlFlow<()> + Send,
{
    async fn process(&mut self, _synk_id: &Uuid, rows: Vec<BatchTiltakSynkRow>) -> ControlFlow<()> {
        (self.0)(rows)
    }
}
