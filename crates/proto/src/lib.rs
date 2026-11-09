pub mod cln {
    tonic::include_proto!("cln");
}

pub mod ember {
    pub mod orchestrator {
        pub mod v1 {
            tonic::include_proto!("ember.orchestrator.v1");
        }
    }
}
