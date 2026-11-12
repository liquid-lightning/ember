pub mod cln {
    tonic::include_proto!("cln");
}

pub mod ember {
    pub mod scheduler {
        pub mod v1 {
            tonic::include_proto!("ember.scheduler.v1");
        }
    }
}
